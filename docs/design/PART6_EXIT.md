# Part 6's exit verification (2026-12-13)

Verification record for ROADMAP M6 Part 6, "Game systems, the rest"
([GAME_SYSTEMS.md](GAME_SYSTEMS.md)), on local branch `m6-part6` through `bdb64a94` (branched off
`main` at `841b5c05`; **not yet pushed**). Every metric below is taken directly from checked
builds, test logs, BS.1770 audio renders and blind cold-agent MCP runs — never estimated.

## A. Core data & solver crate (`crates/specula-fabula`)

- **Zero dependencies & determinism:** depends only on `specula-core`, `#![forbid(unsafe_code)]`,
  `[lints] workspace = true`, classified in `SIMULATION` in `crates/specula/tests/determinism_lints.rs`
  with a byte-identical copy of `crates/specula-physics/clippy.toml`; `BTreeMap`/`BTreeSet` and
  checked integer/fixed-point arithmetic throughout (**34/34 tests PASS** across `lib` 14,
  `story_solver` 8, `reputation_rpg` 6, `voice_report` 6; twin-run `StableHasher` determinism verified).
- **Storyline tree & bounded behavioral reachability solver (`story.rs` + `story/*`):**
  - `specula.story.v1` parser, strongly typed `Cond` (13 variants, capped at 32 nodes / depth 6)
    and `Effect` (17 variants, capped at 16; unknown/bad effects & guards list all valid names),
    deterministic `StoryState` runtime, static graph checks (`unreachable_beat`, `unreachable_ending`,
    `dead_end_beat`, Tarjan SCC `exitless_cycle`, `meaningless_choice`, cross-system references,
    and `unknown_voice_preset` warnings on unrecognized speaker voices).
  - **4,096-state behavioral solver (`solve_reachability`, `MAX_SOLVER_STATES = 4,096`,
    `MAX_SOLVER_EDGES = 32,768`):** deterministic BFS applying real `Reputation` 1-hop spillover and
    `Rpg` XP/level/stat/perk rules with Kleene 3-valued logic for external guards (soundly treating
    story-started active quests as externally completable), catching logic-locked endings/beats/choices
    (`guard_unreachable_ending`/`beat`/`choice`) with plain-English "best reachable value" messages,
    and honestly setting `truncated: true` with zero false-positive flags when the state cap is hit.
- **Reputation (`reputation.rs` + `reputation/state.rs`):** `specula.reputation.v1` parser/validator
  (integer bounds, contiguous non-overlapping tier coverage, no duplicate spillover targets,
  `|num| <= den`, `den > 0`) and deterministic `ReputationState` with exact 1-hop integer rational
  spillover (`delta * num / den`) and clamping.
- **RPG progression (`rpg.rs` + `rpg/{expr,state}.rs`):** `specula.rpg.v1` genre-agnostic
  attributes, strictly monotonic overflow-checked integer `xp_curve` (`max_level <= 200`), safe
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
  workspace-only (`0` external sources), **140/140 `specula-audio` tests PASS** (incl.
  `game_systems_audio` 9/9).
- **Formant/prosody babble & lip-flap envelope (`src/babble.rs` + `babble/synth.rs`):**
  deterministic syllable synthesis seeded by `hash(speaker_id, line_id)` across 7 timbres × 6 moods
  × 8 manners with pre-work caps (`MAX_BABBLE_S = 30`, `MAX_TEXT_BYTES = 1024`, rate `8k..=96k`).
  Measured across all 42 timbre × mood renders at 48 kHz: integrated loudness **`[-20.00, -20.00] LUFS`**,
  max peak **`-2.77 dBFS`**, max 4× true peak **`-2.76 dBTP`**, `0` clipped samples. Returns
  presentation-only `LipFlapEnvelope { fps, samples: Vec<(f32, f32)> }` (capped at 4,096 samples)
  for Part 5's 29-bone facial rig, plus `LipFlapEnvelope::from_pcm` for `.ogg`/`.wav` voice packs.
- **Downstream zero-dep extension traits (`src/providers.rs` + `providers/pack.rs`):**
  - `VoiceProvider` (`VoicePackProvider` with BCP 47 fallback & bounded `512 KiB`/`64 MiB` reads,
    `BabbleProvider`, `SilentCaptionProvider`, `ChainedVoiceProvider`) so external studios can plug
    in custom voice backends without adding dependencies to Specula.
  - `MusicSetProvider` (`PatternMusicProvider`, `VorbisPackProvider`, `DefaultMusicSetProvider`)
    and `AudioAssets` (`MemoryAssets`, `DirAssets` using `std::fs::File::open` with `disk_guard`
    4/4 PASS).
- **Music sets & 2 procedural starter sets (`src/music_set.rs`, `starter_music.rs`):**
  `specula.music_set.v1` strict parser + offline BS.1770 auditor (`audit_music_set`: missing/corrupt
  cues, silence `<= -70 LUFS`, clipping `> -1.0 dBTP`, target LUFS misses, inter-cue `> 6 LU` jumps).
  Both built-in starter sets render and pass BS.1770 across all 5 moods (`title`, `explore`,
  `combat`, `victory`, `defeat`, 0 clipped samples):
  - `fantasy_acoustic`: `-24.00..-23.89 LUFS` (**`0.11 LU`** spread), max true peak `-10.26 dBTP`.
  - `synth_scifi`: `-24.00..-23.81 LUFS` (**`0.19 LU`** spread), max true peak `-11.83 dBTP`.

## C. Engine host, MCP tools, `specula-ludus` & `shell.rs` integration (`crates/specula`)

- **Project `FileKind` validation (`project.rs`, `project_kinds.rs`):** registered
  `FileKind::{Story, Reputation, Rpg, MusicSet, VoicePack}` (`voices/` added to `WAV_FOLDERS` and
  `project_upload` schema), validated directly by `specula-fabula` and `specula-audio::MusicSet::parse`
  with folder `pack_id_mismatch` checks (`project` 138/138 PASS).
- **4 bounded caller-thread MCP tools (`fabula_tools.rs`) + `audio_preview` babble (`audio_tools.rs`):**
  - `story_check` (`ReadOnly`): full cross-system + 4,096-state behavioral solver report.
  - `voice_status` (`ReadOnly`): enforces the **owner's 2026-11-16 speech honesty rule** — scans
    real project stories, `colloquium` dialogue graphs (`line_id`/`line.key`), voice-pack manifests,
    and decoded `.ogg`/`.wav` blobs in `ContentStore`. Wave 3C hardened silence detection
    (`!m.lufs.is_finite() || m.lufs <= -70.0`, blocking 1-sample-spike `-inf` LUFS spoofs),
    speaker/dialogue `voice` preset validation (`unknown_voice_preset` warning; bogus presets count
    as `captions_only`, never `babble`), and `(file, code, at)` problem deduplication.
  - `music_set_check` (`ReadOnly`, concurrency cap `2`): offline BS.1770 audit of project or starter sets.
  - `music_set_play` (`Lead` for live changes; `{}` read open to all): live crossfade, ducking,
    stop, and `--audio null` verification via `audio_played` / `audio_levels`.
  - `audio_preview` `"babble"` spec: offline BS.1770 metrics + `lip_flap` summary with structured
    `'babble.profile'` / `'babble.manner'` field errors listing valid presets/timbres/moods/manners.
  - Wired into `authority.rs` (12/12), `toolscope.rs` (`story` family + tightened family briefs
    keeping all **244** hosted-game tools on 1 catalog page at `17,661 B`, `1,216 B` headroom under
    `MAX_CATALOG_BYTES = 16,384 B`), `toolkits.rs` (`write_story` kit + `make_sound.more`),
    `catalog.rs`, `orient.rs`, and all engine guards (`engine_thread_guard` 3/3, `disk_guard` 4/4,
    `mount_hold_guard` 4/4, `wholesale_guard` 2/2, `authority_guard` 3/3, `write_policy_guard` 8/8,
    `print_guard` 2/2, `clock_guard` 10/10, `determinism_lints` 4/4, `zero_dep` 1/1).
- **`specula-ludus` & `shell.rs` presentation integration:** optional `music_set` and `captions`
  fields on `GameFile` (`specula-ludus` 33/33 PASS), persistent per-player `captions` accessibility
  toggle (`sim: false`, zero `world_hash` impact), built-in `caption_bar` resolving `{key, text}`
  via `specula-lingua`, and off-thread presentation-only `VoiceDirector` (`VoicePack -> Babble ->
  Silent`, active `LipFlapEnvelope` sampler, fade-out on caption clear) & `MusicDirector` (phase
  tracking + Lead override preservation; `shell` 30/30, `audio_service` 6/6 PASS).

## D. Optional `specula-sdk`-only gameplay modules (`games/{fabula,fama,gradus}`)

- **Strict `specula-sdk`-only boundary:** `games/fama` (`order: 45`), `games/gradus` (`order: 50`)
  and `games/fabula` (`order: 60`) depend solely on `specula-sdk` in `[dependencies]`, keep C ABI
  v1 untouched, carry `#![deny(unsafe_code)]`, `[lints] workspace = true`, `crate-type = ["cdylib",
  "rlib"]`, `[features] linked = []`, and byte-identical `clippy.toml` copies (`SIMULATION` +
  `UNSAFE_ALLOWED` in `determinism_lints.rs`). State lives solely in entity `props.{reputation, rpg,
  story}`; cross-module writes travel via events with `Event::from` forged-notice refusal.
- **Additive backwards-compatible seams:** `games/colloquium` (optional `reputation`/`rep_tier`/
  `stat`/`level`/`perk` conditions, `reputation`/`xp`/`story_*` effects, `line_id`/`manner` +
  `caption` state) and `games/quaestio` (optional `reputation`/`xp`/`story_beat` rewards) preserve
  100% compatibility with existing `dialogue.json`, `quests.json`, `exemplum` (5/5 PASS) and live
  `gmods_check` (PASS).
- **Golden parity & 7-module RPG proof (`games/fabula/tests/rpg_systems.rs`, 5/5 PASS; 31/31 across
  all 6 module crates):** validates embedded `story.json`/`reputation.json`/`rpg.json` through
  `specula_fabula::validate_project` (`0` errors, `0` warnings, 3/3 endings reachable), walks TWO
  branching paths (`watch_victory` & `guild_ending`) across all 7 linked modules (`inventarium` +
  `facultas` + `colloquium` + `quaestio` + `fabula` + `fama` + `gradus`), and proves twin-run
  `world_hash` determinism, journal replay parity, mid-story save/load parity, and forged-event
  refusal.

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
- **Full workspace gate & live checks:**
  - `examen gate --all` (`ca4ed071`, `rustc 1.100.0`, RTX 4090 Laptop GPU): **PASSED (`exit 0`,
    1h21m25s)** — **5,372 passed, 0 failed**, `repeat-1..5` (`1,579/1,579` each, `0` flakes),
    `slow-workers` (`1,579/1,579`), `speed` (`44/44` across 12 crates, factor `1.25×–1.50×`),
    `clippy` + `clippy-linux` (`0` warnings), `build-debug` + `build-release` (`exit 0`).
  - `examen live` (`ca4ed071` `C:/lv/p6-live` 72/74 + `bdb64a94` `C:/lv/p6-live2` 2/2): **74/74
    PASS (`exit 0`)**, including `toolscope_check` (`244` tools in 1 page, `17,661 B`) and
    `edswarm_check` (`cpu_frame_p95_ms` `0.475 -> 0.549 ms`, `0` validation errors).
- **Non-blocking future UX follow-ups (honestly recorded, not Part 6 blockers):**
  1. `orient.rs` `initialize.instructions` still prints `"No project is open"` when launched with
     `--project <dir>` (while `tools_catalog {}` immediately reports `"Project: one is open"`).
  2. Optional `story_schema` helper tool (alongside `model_schema`/`lex_schema`) for zero-trial-and-error
     first-call schema discovery.
  3. Biped `walk` arm carry retains ~35–40° A-pose abduction in `sprite_villager_8dir_p6.png`
     (tracked for Part 11b animation/silhouette polish).
