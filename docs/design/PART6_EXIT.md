# Part 6's exit verification (2026-12-13)

Verification record for ROADMAP M6 Part 6, "Game systems, the rest"
([GAME_SYSTEMS.md](GAME_SYSTEMS.md)), on local branch `m6-part6` through `737a1f45` (branched off
`main` at `841b5c05`; **not yet pushed**; Adversarial Review Rounds 1 & 2 closed and verified via
final `examen gate --all` and affected `examen live` on `737a1f45`). Every metric below is taken
directly from checked builds, test logs, BS.1770 audio renders and blind cold-agent MCP runs —
never estimated.

## A. Core data & solver crate (`crates/specula-fabula`)

- **Zero dependencies & determinism:** depends only on `specula-core`, `#![forbid(unsafe_code)]`,
  `[lints] workspace = true`, classified in `SIMULATION` in `crates/specula/tests/determinism_lints.rs`
  with a byte-identical copy of `crates/specula-physics/clippy.toml`; `BTreeMap`/`BTreeSet` and
  checked integer/fixed-point arithmetic throughout (**37/37 tests PASS** across `lib` 14,
  `story_solver` 10, `reputation_rpg` 7, `voice_report` 6; twin-run `StableHasher` determinism verified).
- **Storyline tree & bounded behavioral reachability solver (`story.rs` + `story/*`):**
  - `specula.story.v1` parser, strongly typed `Cond` (13 variants, capped at 32 nodes / depth 6)
    and `Effect` (17 variants, capped at 16; unknown/bad effects & guards list all valid names),
    deterministic `StoryState` runtime, static graph checks (`unreachable_beat`, `unreachable_ending`,
    `dead_end_beat`, Tarjan SCC `exitless_cycle`, `meaningless_choice`, cross-system references,
    and `unknown_voice_preset` warnings on unrecognized speaker voices).
  - **4,096-state behavioral solver (`solve_reachability`, `MAX_SOLVER_STATES = 4,096`,
    `MAX_SOLVER_EDGES = 32,768`):** deterministic BFS applying real `Reputation` 1-hop spillover and
    `Rpg` XP/level/stat/perk rules with Kleene 3-valued logic for external guards (Round 1A `H2`:
    limits `driven_quests` to story-started quests, explores external `quest_hooks` from reachable
    states and chained `QuestStart` hooks via a bounded worklist, and downgrades external-channel-mutable
    `guard_unreachable_ending` locks to Warning while keeping closed-world story-var/visited/quest
    impossibilities as hard Errors), plain-English "best reachable value" messages, and honest
    `truncated: true` with zero false-positive flags when the state cap is hit.
- **Reputation (`reputation.rs` + `reputation/state.rs`):** `specula.reputation.v1` parser/validator
  (integer bounds, contiguous non-overlapping tier coverage, no duplicate spillover targets,
  `|num| <= den`, `den > 0`), deterministic `ReputationState` with exact 1-hop integer rational
  spillover (`delta * num / den`) and clamping, and canonical `to_json(&rep)` emitting `scores` +
  `tiers` matching `games/fama` (`H4`).
- **RPG progression (`rpg.rs` + `rpg/{expr,state}.rs`):** `specula.rpg.v1` genre-agnostic
  attributes, strictly monotonic overflow-checked integer `xp_curve` (`MAX_LEVEL = 999`), safe
  integer/fixed-point derived-stat expression AST (rejecting div-by-zero, cycles and `i64` overflow),
  perks & equipment slot bonuses, and deterministic `RpgState`.
- **Captions, voice packs & downstream modularity (`voice.rs`, `report.rs`):** `specula.voice_pack.v1`
  parser with BCP 47 parent-tag fallback (`rsplit_once('-')`, e.g. `zh-Hans-CN -> zh-Hans -> zh`),
  `licence` requirement, validated `gain_db`/`trim_start_s`/`trim_end_s`, error-first problem caps
  (`MAX_REPORT_PROBLEMS = 100`, `MAX_UNVOICED_LISTED = 64`), honest `evaluate_project_speech`
  across all four `SpeechMode`s (`CaptionsOnly | Babble | VoicePack | Mixed`), and object-safe
  zero-dep `StoryLookup` trait for custom downstream host stores.

## B. Zero-dep babble synthesis, lip-flap envelope, extension traits & music sets (`crates/specula-audio`)

- **Pure safe zero-dep modules:** `#![forbid(unsafe_code)]` on all new modules, `Cargo.lock`
  workspace-only (`0` external sources), **141/141 `specula-audio` tests PASS** (incl.
  `game_systems_audio` 10/10).
- **Formant/prosody babble & lip-flap envelope (`src/babble.rs` + `babble/synth.rs`):**
  deterministic syllable synthesis seeded by `hash(speaker_id, line_id)` across 7 timbres × 6 moods
  × 8 manners with pre-work caps (`MAX_BABBLE_S = 30`, `MAX_TEXT_BYTES = 1024`, rate `8k..=96k`).
  Measured across all 42 timbre × mood renders at 48 kHz: integrated loudness **`[-20.00, -20.00] LUFS`**,
  max peak **`-2.77 dBFS`**, max 4× true peak **`-2.76 dBTP`**, `0` clipped samples. Returns
  presentation-only `LipFlapEnvelope { fps, samples: Vec<(f32, f32)> }` (capped at 4,096 samples)
  plus `LipFlapEnvelope::from_pcm` for `.ogg`/`.wav` voice packs; live playback exposes openness in
  `audio_levels` (`voice_lip_flap`) and `shell.rs` UI state (`caption.lip_flap`, `0.0..=1.0`), with
  direct scene-entity jaw/facial-rig binding deferred (`M3`).
- **Downstream zero-dep extension traits (`src/providers.rs` + `providers/pack.rs`):**
  - `VoiceProvider` (`VoicePackProvider` with BCP 47 fallback, finite trim validation, clamped
    `-48..=+24 dB` combined gain `L3`, and bounded `512 KiB`/`64 MiB` reads; `BabbleProvider`;
    `SilentCaptionProvider`; `ChainedVoiceProvider`), pluggable into the host via
    `AudioService::set_voice_provider` (`M2`).
  - `MusicSetProvider` (`PatternMusicProvider`, `VorbisPackProvider`, `DefaultMusicSetProvider`)
    and `AudioAssets` (`MemoryAssets`, `DirAssets` using `std::fs::File::open` with `disk_guard`
    4/4 PASS), pluggable into the host via `AudioService::set_music_set_provider` (`M2`).
- **Music sets & 2 procedural starter sets (`src/music_set.rs`, `starter_music.rs`):**
  `specula.music_set.v1` strict parser (`MAX_CROSSFADE_S = 10.0`, `target_lufs -36..-10`, default
  `-24.0`) + offline BS.1770 auditor (`audit_music_set`: missing/corrupt cues, clamped
  `StreamSource::read` count `n.min(want)`, silence `<= -70.0 LUFS` `L3`, clipping `> -1.0 dBTP`,
  target LUFS misses, inter-cue `> 6 LU` jumps). Both built-in starter sets render and pass BS.1770
  across all 5 core moods (`title`, `explore`, `combat`, `victory`, `defeat`, 0 clipped samples):
  - `fantasy_acoustic`: `-24.00..-23.89 LUFS` (**`0.11 LU`** spread), max true peak `-10.26 dBTP`.
  - `synth_scifi`: `-24.00..-23.81 LUFS` (**`0.19 LU`** spread), max true peak `-11.83 dBTP`.

## C. Engine host, MCP tools, `specula-ludus` & `shell.rs` integration (`crates/specula`)

- **Project `FileKind` validation (`project.rs`, `project_kinds.rs`):** registered
  `FileKind::{Story, Reputation, Rpg, MusicSet, VoicePack}` (`voices/` added to `WAV_FOLDERS` and
  `project_upload` schema), validated directly by `specula-fabula` and `specula-audio::MusicSet::parse`
  with folder `pack_id_mismatch` checks (`project` 138/138 PASS). These five kinds intentionally
  stay outside `never_allowed` so authors/agents can save work-in-progress drafts with
  `allow_errors: true` (matching `Recipe`/`UiScreen`/`Music`/`Timeline`, documented in `L5`).
- **4 bounded caller-thread MCP tools (`fabula_tools.rs`) + `audio_preview` babble (`audio_tools.rs`):**
  - `story_check` (`ReadOnly`): full cross-system + 4,096-state behavioral solver report.
  - `voice_status` (`ReadOnly`, concurrency cap `MAX_VOICE_AUDITS = 2`, per-call decode cap
    `MAX_VOICE_VERIFY_FILES = 256` over pack-referenced files only, `M4`): enforces the **owner's
    2026-11-16 speech honesty rule** — scans real project stories (and `colloquium` dialogue graphs
    when unscoped; skipped when `story` filter is set, `M4`), voice-pack manifests, and decoded
    `.ogg`/`.wav` blobs in `ContentStore`. Hardened in Wave 3C & Round 1A (`H1`): verifies every
    mapped line after `trim_start_s`/`trim_end_s` slicing and clamped `effective_voice_gain_db`,
    requiring duration `>= 0.08 s`, active speech `>= 0.05 s` (span and active 10 ms RMS windows
    `> -40 dBFS`), peak `>= 1e-4`, and finite integrated loudness `> -70.0 LUFS` (blocking 1-sample
    clicks, full-scale impulses in silence, out-of-range trims, and `-48 dB` silencing), validating
    speaker/dialogue `voice` presets (`unknown_voice_preset`), and deduplicating problems.
  - `music_set_check` (`ReadOnly`, concurrency cap `2`): offline BS.1770 audit of project or starter sets.
  - `music_set_play` (`Lead` for live changes; `{}` read open to all): live crossfade, ducking,
    stop, and `--audio null` verification via `audio_played` / `audio_levels`.
  - `audio_preview` `"babble"` spec: offline BS.1770 metrics + `lip_flap` summary with structured
    `'babble.profile'` / `'babble.manner'` field errors listing valid presets/timbres/moods/manners.
  - `audio_levels`: exposes active `voice_lip_flap` (`active`, `speaker`, `openness` in concise
    form; full `line_id`/`source`/`provider`/`duration_s` in detailed form, `M3`).
  - Wired into `authority.rs` (12/12), `toolscope.rs` (`story` family + tightened family briefs
    keeping `families_bytes = 15,168 B` — `1,216 B` headroom under `MAX_CATALOG_BYTES = 16,384 B` —
    so all **244** hosted-game tools stay on 1 catalog page at `17,661 B` total JSON),
    `toolkits.rs` (`write_story` kit + `make_sound.more`), `catalog.rs`, `orient.rs`, and all
    engine guards (`engine_thread_guard` 3/3, `disk_guard` 4/4, `mount_hold_guard` 4/4,
    `wholesale_guard` 2/2, `authority_guard` 3/3, `write_policy_guard` 8/8, `print_guard` 2/2,
    `clock_guard` 10/10, `determinism_lints` 4/4, `zero_dep` 1/1).
- **`specula-ludus` & `shell.rs` presentation integration:** optional `music_set` and `captions`
  fields on `GameFile` (`specula-ludus` 33/33 PASS), persistent per-player `captions` accessibility
  toggle (`sim: false`, zero `world_hash` impact), built-in `caption_bar` resolving `{key, text}`
  via `specula-lingua` and updating live presentation-only `caption.lip_flap` (`0.0..=1.0`, `M3`),
  non-blocking off-thread `VoiceDirector` (`custom VoiceProvider -> VoicePack -> Babble -> Silent`,
  with `ProjectAudioSnapshot` voice index parsed strictly on `specula-audio-worker`, `M6`) &
  `MusicDirector` (deferred off-thread `music_sets/*.json` parsing, phase tracking, Lead override
  preservation, custom `MusicSetProvider` injection, and `music.*` control keys never leaking into
  `shell.shown`/`unshown`, `M2`/`M6`).

## D. Optional `specula-sdk`-only gameplay modules (`games/{fabula,fama,gradus}`)

- **Strict `specula-sdk`-only boundary:** `games/fama` (`order: 45`), `games/gradus` (`order: 50`)
  and `games/fabula` (`order: 60`) depend solely on `specula-sdk` in `[dependencies]`, keep C ABI
  v1 untouched, carry `#![deny(unsafe_code)]`, `[lints] workspace = true`, `crate-type = ["cdylib",
  "rlib"]`, `[features] linked = []`, and byte-identical `clippy.toml` copies (`SIMULATION` +
  `UNSAFE_ALLOWED` in `determinism_lints.rs`). State lives solely in entity `props.{reputation, rpg,
  story}`; cross-module writes travel via events with `Event::from` forged-notice refusal (Round 1A
  `H3` also gates `gradus_perk`/`gradus_unlock_perk` `"free": true` strictly on `e.from == "fabula"`,
  refusing untrusted callers with `gradus_refused { code: "forged" }`).
- **Runtime parity & initialization (`H4`):** `games/fama` seeds configured `initial` scores and
  resolved `tiers` into `props.reputation` on boot and on `fama_init` (triggered by `fabula` /
  `colloquium` for late-spawned actors), eliminating uninitialized `0`/missing-tier drift, while
  `games/fabula` refreshes `props.story.choices` automatically on genuine `fama_changed`,
  `fama_initialized`, `gradus_leveled`, `gradus_stat_changed`, `quaestio_started`/`completed`, and
  `inventarium_changed` notices.
- **Additive backwards-compatible seams:** `games/colloquium` (optional `reputation`/`rep_tier`/
  `stat`/`level`/`perk` conditions, `reputation`/`xp`/`story_*` effects, `line_id`/`manner` +
  `caption` state) and `games/quaestio` (optional `reputation`/`xp`/`story_beat` rewards) preserve
  100% compatibility with existing `dialogue.json`, `quests.json`, `exemplum` (5/5 PASS) and live
  `gmods_check` (PASS).
- **Golden parity & 7-module RPG proof (`games/fabula/tests/rpg_systems.rs`, 6/6 PASS; 32/32 across
  all 6 module crates):** validates embedded `story.json`/`reputation.json`/`rpg.json` through
  `specula_fabula::validate_project` (`0` errors, `0` warnings, 3/3 endings reachable), walks TWO
  branching paths (`watch_victory` & `guild_ending`) across all 7 linked modules (`inventarium` +
  `facultas` + `colloquium` + `quaestio` + `fabula` + `fama` + `gradus`), and proves twin-run
  `world_hash` determinism, journal replay parity, mid-story save/load parity, initial-reputation /
  `on_enter` choice refresh parity, and forged-event refusal (incl. forged `free: true` perks).

## E. Blind cold-agent proof & full gate / live verification

- **Blind cold-agent MCP run (`0` repo files read, zero `cargo`, `--audio null` + RTX 4090):**
  discovered all 235 standalone tools / 17 plans / 78 kinds (`exemplar_list {}` `2,886 B`), caught
  an intentionally logic-locked ending via `story_check`'s 4,096-state solver and cleared it after
  editing, verified `voice_status` speech honesty across babble-only and mixed (1 real uploaded
  48 kHz WAV + 1 missing fake WAV -> `voiced_count: 1`, `babble_count: 4`, `mode: "mixed"`),
  audited both starter music sets via `music_set_check`, live-swapped `fantasy_acoustic -> synth_scifi`
  via `music_set_play` with non-silent mix confirmed in `audio_played`/`audio_levels` (`0` overs,
  `0` starved frames), verified `audio_preview` babble (`-20.0 LUFS`, `lip_flap` 111 samples), and
  proved all 5 Bucket A UX upgrades + `off_ground` spoof rejection + 2 live RTX 4090 captures
  (`p6_cold_variants.png`, `sprite_villager_8dir_p6.png`, independently reviewed cold). Every
  actionable defect surfaced (`voice_status` `-inf` silence check, bogus speaker voice presets,
  duplicate `missing_voice_file`, `babble.profile`/`manner` field errors, valid-effects listing,
  `project_upload` `voices/` doc) was fixed and unit-tested in Wave 3C (`a60bd97b`).
- **Full workspace gate & live checks (`737a1f45`):**
  - `examen gate --all` (`737a1f45`, `rustc 1.100.0`, RTX 4090 Laptop GPU): **PASSED (`exit 0`,
    2h14m27s)** — **5,387 passed, 0 failed** (`drivers_not_loaded: 0`), `repeat-1..5` (`1,586/1,586`
    each, `0` flakes), `slow-workers` (`1,586/1,586`), `speed` (`44/44` across 12 crates, factor
    `1.36×–1.56×`), `clippy` + `clippy-linux` (`0` warnings), `build-debug` + `build-release` (`exit 0`).
  - `examen live`: full **74/74 PASS** (`ca4ed071` `C:/lv/p6-live` 72/74 + `bdb64a94` `C:/lv/p6-live2`
    2/2, incl. `toolscope_check` `244` tools in 1 page `17,661 B` & `edswarm_check` `+0.074 ms`),
    plus **14/14 PASS** (`exit 0`, `12m12s`) affected live re-run on final code commit `737a1f45`
    (`C:/lv/p6-live-final`: `a11y_check`, `anim_check`, `audio_check`, `determinism_check`,
    `foliage_check`, `gmods_check`, `grass_check`, `model_gallery`, `project_check`, `save_check`,
    `toolscope_check`, `ui_check`, `new_project_check`, `sprite_check`).
- **Non-blocking future UX follow-ups (honestly recorded, not Part 6 blockers):**
  1. `orient.rs` `initialize.instructions` still prints `"No project is open"` when launched with
     `--project <dir>` (while `tools_catalog {}` immediately reports `"Project: one is open"`).
  2. Optional `story_schema` helper tool (alongside `model_schema`/`lex_schema`) for zero-trial-and-error
     first-call schema discovery.
  3. Direct entity-speaker rig binding driving Part 5's 29-bone facial rig (`jaw` / `mouth_*`) from
     `AudioService::sample_lip_flap` once a scene entity-to-speaker rig link is defined.
  4. Biped `walk` arm carry retains ~35–40° A-pose abduction in `sprite_villager_8dir_p6.png`
     (tracked for Part 11b animation/silhouette polish).

## F. Adversarial Review Round 1 (`#461`) Closure (`66c1ee94`, `2d253346`)

An independent read-only adversarial audit of `6691830e` found **0 Critical, 4 High (`H1`–`H4`),
7 Medium (`M1`–`M7`), and 5 Low (`L1`–`L5`)** defects. Every single finding was fixed at root cause
with regression tests and landed on `m6-part6` (`66c1ee94` Round 1B + `2d253346` Round 1A + `a7373e19`
doc reconciliation), then audited by Adversarial Reviewer #2 (`#470`, Section G below):

| ID | Summary | Closure |
|---|---|---|
| `H1` | 3 `voice_status` speech-honesty bypasses (1-sample click, 0.99 impulse, ignored trim/gain) | Per-line trim + clamped gain verification, `duration_s >= 0.08`, `active_s >= 0.05`, active 10 ms RMS windows `>= 0.05 s`, finite trim checks (`fabula_tools.rs`, `pack.rs`) |
| `H2` | Behavioral solver false-positive `guard_unreachable_ending` on external quests / channels | `driven_quests` restricted to story-started quests; external `quest_hooks` & chained `QuestStart` hooks explored from reachable states; external-channel-mutable locks downgraded to Warning while closed-world locks remain Error (`solver.rs`, `solver_explain.rs`) |
| `H3` | `games/gradus` unauthenticated `"free": true` perk privilege escalation | `free: true` on `gradus_perk`/`gradus_unlock_perk` gated strictly on `e.from == "fabula"` (`gradus_refused { code: "forged" }` otherwise) |
| `H4` | Uninitialized `props.reputation` drift & stale `on_enter` `props.story.choices` | `ReputationState::to_json(&rep)` emits `scores` + `tiers`; `games/fama` initializes on boot & `fama_init`; `games/fabula` refreshes `props.story.choices` on cross-module notices |
| `M1` | Spec/exit-doc drift (`GAME_SYSTEMS.md`, `PART5_EXIT.md`, `PART6_EXIT.md`, `HANDOFF.md`) | All four docs (plus `PART4_EXIT.md`) reconciled against actual types, limits, events, test coverage, and branch state |
| `M2` | Downstream `VoiceProvider`/`MusicSetProvider` traits unwired in `AudioService` | Added `AudioService::set_voice_provider` & `set_music_set_provider` with built-in fallback and unit test |
| `M3` | Lip-flap sampler dead code outside unit tests | Exposed active `voice_lip_flap` in `audio_levels` (concise/detailed) and live `caption.lip_flap` in `shell.rs` UI state; direct scene-rig jaw binding honestly documented as deferred |
| `M4` | `voice_status` unbounded decode DoS & `story` filter dialogue leak | Added `MAX_VOICE_AUDITS = 2`, `MAX_VOICE_VERIFY_FILES = 256`, referenced-only decoding, and dialogue skip when `story` filter is set |
| `M5` | `exemplar_take { colors }` broken on all 10 `landform`/`water` splat kinds + `waterfall` | Propagated `color_override` into terrain `splat` layers and `waterfall` gradient (byte-identical when omitted; 315 default pins untouched; verified in `env_libraries.rs`) |
| `M6` | Sync multi-MiB JSON parse on engine thread + `music.*` key leak into `shell.shown` | Deferred `ProjectAudioSnapshot` voice index & shell `music_set` parsing to `specula-audio-worker` (verified off calling thread under `Mode::Null`); added `continue;` on `music.*` arms in `shell.rs` |
| `M7` | `bend.rs` male-only sweeps; `N1` & `§11.1`/`§11.2` wording honesty | Added `Sex::Female` sweeps to `bend.rs` (`0` self-ix/`0` flips on 44/44, `42/44` strict + `167.72°` fold on `hip_{l,r}_flex_42`, `76` full-ROM violations vs Male's `87`); tightened `forma.rs` & `exemplaria_section11.rs` doc comments |
| `L1` | `clip_schema()` omissions, `anim_filmstrip` missing `seed`, `Kind::over` `use_kind_colors` | Added missing gait/wobble fields to `clip_schema()`, wired `seed` into `anim_filmstrip`, added `Kind::use_kind_colors_explicit: Option<bool>` |
| `L2` | `mountain_river` with `skirt: "none"` kept elevated `base` & negative `placement_y_offset` | Fixed `write_river` `"none"` to flush `base = 0.0`, `skirt_depth = 0.0`, `placement_y_offset = 0.0` (default `"slab"` byte-identical) |
| `L3` | `audit.rs` `<` vs `<=` silence, over-reporting `StreamSource::read`, unclamped voice gain | Fixed `<= SILENCE_LUFS`, clamped `n.min(want)`, added `effective_voice_gain_db` `-48..=+24 dB` clamp |
| `L4` | `PART5_EXIT.md:111` `specula-anim` `144` vs `145` tests | Corrected to exact `145/145` |
| `L5` | `FileKind::{Story, Reputation, Rpg, MusicSet, VoicePack}` omitted from `never_allowed` | Confirmed & documented intentional draft-save `allow_errors: true` behaviour in `project_kinds.rs` |

## G. Adversarial Review Round 2 (`#470`) Closure (`737a1f45`)

A second independent read-only adversarial audit of `841b5c05..a7373e19` verified all Round 1 closures
and surfaced **0 Critical, 4 High (`R2-H1`–`R2-H4`), 4 Medium (`R2-M1`–`R2-M4`), and 2 Low
(`R2-L1`–`R2-L2`)** residual/new defects. All 8 code findings were fixed with targeted regression
tests in `737a1f45` (passing final `examen gate --all` `5,387/5,387` and `14/14` affected live checks)
and both doc findings were closed in this final doc commit:

| ID | Summary | Closure (`737a1f45` + final docs) |
|---|---|---|
| `R2-H1` | `voice_status` pure-DC silent WAV bypass & `>120 s` unplayable files | Subtracted per-channel DC mean & enforced per-10ms AC-RMS (`>= 1e-4`); checked WAV/Ogg total frame count against `MAX_VOICE_LINE_S` (`120 s`) playback cap before decoding (`fabula_tools.rs`) |
| `R2-H2` | `voice_status` 256-file budget spent across all locales/lines before filtering | Collected target `needed_line_keys` first, ranked packs by `locale_specificity`, skipped non-matching locales and unrelated lines without spending decode budget (`fabula_tools.rs`) |
| `R2-H3` | `props.rpg` uninitialized drift + stale `colloquium`/`fabula` choices | Seeded `props.rpg` on boot & `gradus_init` in `games/gradus` (emitted by `fabula`/`colloquium`); refreshed `colloquium` choices on genuine `fama_*`/`gradus_*` and `fabula` choices on `colloquium_*`/`gradus_initialized` |
| `R2-H4` | TOCTOU race in `music_set_play(lazy=true)` + dropped loop points | Committed baseline state in first `self.music` lock before `self.crossfade(...)`, writing only `voice`/`handle` after; honored `cue.loop_start_frame`/`loop_end_frame` in `LazyMusicStream` (`audio_service.rs`) |
| `R2-M1` | `solver_explain` over-downgraded impossible bounds & checked only first frontier | Bounds-checked `Rep`/`RepTier`/`Level`/`Stat`/`Perk` against `reputation`/`rpg` limits, gated `Flag` on `dialogue` channel, and inspected ALL frontier choices reaching an ending (`solver_explain.rs`, `rpg.rs`) |
| `R2-M2` | `exemplar_take { colors, use_kind_colors }` GPU no-op on `tree` leaves & 5 `plant` kinds | Wired `w.color_override("leaf"\|"stem"\|"blossom")` into `tree::mask` & all 5 `plant` texgraphs (byte-identical when omitted; 315 default pins intact; baked `TextureSet.base_color` RGB verified in `env_libraries.rs`) |
| `R2-M3` | `Interval::clamp_bounds` allowed dynamic crossing `clamp` bounds (`lo_b.lo > hi_b.hi`) | Tightened to reject `lo_b.hi > hi_b.lo` in both `crates/specula-fabula/src/rpg/expr.rs` and `games/gradus/src/expr.rs` |
| `R2-M4` | `AudioService::speak_caption` left stale `v.envelopes` & lacked generation guard | Cleared `v.envelopes` on `speak_caption` and added `VoiceDirector.generation` checked by `LazyVoiceStream` (`audio_service.rs`) |
| `R2-L1` | `GAME_SYSTEMS.md` listed `fama_add` instead of emitted `fama_change` | Reconciled `docs/design/GAME_SYSTEMS.md` §8 table & `quaestio` note (`fama_change`, noting `fama_add` alias) |
| `R2-L2` | Stale test counts & unqualified `44/44` bend summary in 4 doc spots | Reconciled `CHANGELOG.md`, `PART4_EXIT.md`, `HANDOFF.md`, and `ROADMAP.md` with exact `737a1f45` counts and Male `44/44` / Female `42/44` (+ `167.72°` hip fold) bend results |
