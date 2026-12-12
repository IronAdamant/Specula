# Design: optional game systems (story, captions and voices, reputation, RPG, music sets)

Status: **M6 Part 6 specification** (2026-12-13). Grounded in [ROADMAP.md](../ROADMAP.md) ("Game systems as optional
data, and memory for whoever builds the game"), [GAMEPLAY_MODULES.md](GAMEPLAY_MODULES.md), [AUDIO.md](AUDIO.md),
[FIRST_HOUR.md](FIRST_HOUR.md), [ACCESSIBILITY.md](ACCESSIBILITY.md), [LOCALISATION.md](LOCALISATION.md),
[DETERMINISM.md](DETERMINISM.md), [MODULES.md](MODULES.md), [PROJECT_DATA.md](PROJECT_DATA.md),
[ANIMATION.md](ANIMATION.md), and [AUTHORITY.md](AUTHORITY.md).

## 1. Goal and scope

Outcome/score conditions (`specula-ludus` + `game_state`) and project memory (`specula-memoria` + `memory_*`) shipped
in M6 Part 3 ([FIRST_HOUR.md](FIRST_HOUR.md)). Part 6 completes the owner's 2026-11-16 optional game-systems suite as
data that agents edit through project tools, humans edit through tools or the editor, and the engine checks and
explains in plain English for non-technical developers:

| System | Project file(s) | Format | FileKind | Runtime owner | World state |
|---|---|---|---|---|---|
| Storyline tree & captions | `assets/story/*.json` | `specula.story.v1` | `story` | `games/fabula` | `props.story` |
| Voice packs & babble | `assets/voices/<pack>/pack.json`, `*.ogg`/`*.wav` | `specula.voice_pack.v1` | `voice_pack`, `ogg`, `wav` | `specula-audio` + `shell.rs` | presentation only |
| Reputation | `assets/reputation.json` | `specula.reputation.v1` | `reputation` | `games/fama` | `props.reputation` |
| Optional RPG setup | `assets/rpg.json` | `specula.rpg.v1` | `rpg` | `games/gradus` | `props.rpg` |
| Music sets | `assets/music_sets/*.json` | `specula.music_set.v1` | `music_set` | `specula-audio` | presentation only |

**All systems are optional.** A game that omits any of these files runs unchanged. Every simulation crate and module
follows Foundations F1–F6: zero third-party crates, strict determinism (integers and `BTreeMap`/`BTreeSet` everywhere
in simulation; presentation-only audio/lip-flap never enters `world_hash`, saves, or replays), and "cost before work"
caps checked before allocation or evaluation.

---

## 2. Storyline tree (`specula.story.v1`)

**Path:** `assets/story/<name>.json` (`FileKind::Story`).
**Purpose:** Narrative beat tree sitting above dialogue (`colloquium`), quests (`quaestio`), and timelines: story entry
at `start` and on quest init (`quest_hooks`), spoken `{key, text}` captions with `manner`, `on_enter` effects, guarded
choices (`if` + `do`), declared endings, and static + bounded behavioral verification.

### 2.1 JSON schema

```json
{
  "format": "specula.story.v1",
  "id": "main",
  "title": { "key": "story.main.title", "text": "The Ashen Watch" },
  "about": "Introductory chapter covering the watchtower quest and guild choice.",
  "start": "arrival",
  "quest_hooks": {
    "watch_fires": "fires_started"
  },
  "flags": ["warned_warden", "kept_seal"],
  "vars": {
    "trust_tokens": { "default": 0, "min": 0, "max": 10 }
  },
  "speakers": {
    "narrator": { "name": { "key": "speaker.narrator", "text": "Narrator" }, "default_manner": "neutral" },
    "warden": {
      "name": { "key": "speaker.warden", "text": "Warden Mirek" },
      "voice": "gruff_baritone",
      "default_manner": "urgent"
    }
  },
  "beats": {
    "arrival": {
      "speaker": "warden",
      "title": { "key": "story.main.arrival.title", "text": "At the Gate" },
      "lines": [
        { "key": "story.main.arrival.01", "text": "The mist is rising early tonight.", "manner": "urgent" },
        { "key": "story.main.arrival.02", "text": "Will you light the watch fires or ride straight to the guild?", "manner": "neutral" }
      ],
      "on_enter": [
        { "music_mood": "tension" }
      ],
      "choices": [
        {
          "id": "aid_warden",
          "line": { "key": "story.main.arrival.aid", "text": "I will light the fires." },
          "if": { "rep": ["watch", "gte", 0] },
          "do": [
            { "flag_set": "warned_warden" },
            { "rep_add": ["watch", 25] },
            { "quest_start": "watch_fires" }
          ],
          "next": "fires_started"
        },
        {
          "id": "ride_guild",
          "line": { "key": "story.main.arrival.guild", "text": "The guild pays better." },
          "do": [
            { "rep_add": ["guild", 20] },
            { "var_add": ["trust_tokens", 1] }
          ],
          "next": "guild_ending"
        }
      ]
    },
    "fires_started": {
      "speaker": "narrator",
      "lines": [
        { "key": "story.main.fires.01", "text": "Orange light breaks across the valley." }
      ],
      "on_enter": [{ "xp_add": 100 }],
      "next": "watch_ending"
    },
    "watch_ending": {
      "speaker": "warden",
      "lines": [{ "key": "story.main.end.watch", "text": "The valley stands another night." }],
      "ending": true,
      "ending_kind": "victory"
    },
    "guild_ending": {
      "speaker": "narrator",
      "lines": [{ "key": "story.main.end.guild", "text": "Coin clinks in the dark while the gate falls silent." }],
      "ending": true,
      "ending_kind": "neutral"
    }
  }
}
```

### 2.2 Field rules and caps

- **Strict unknown-key rejection:** every object refuses unknown keys by name, listing the valid keys.
- **Identifiers:** `id`, beat ids, choice ids, speaker ids, flag names, var names, and quest ids match
  `[a-z][a-z0-9_]{0,63}`.
- **String-table keys:** every `{key, text}` has `key` matching `[a-z][a-z0-9_.-]{0,95}` and `text` of `1..=1024` UTF-8
  bytes with hidden Unicode controls rejected (bidi overrides/isolates, Unicode tags, BOM, line/paragraph separators,
  matching [LOCALISATION.md](LOCALISATION.md)).
- **`manner`:** optional enum on speakers (`default_manner`) and caption lines (`manner`), defaulting to `"neutral"`:
  `neutral | whisper | shout | urgent | warm | cold | sad | happy | angry | mysterious`.
- **Beat transitions:**
  - If `ending: true`: `choices` must be absent/empty and `next` must be absent/`null`; optional `ending_kind` is
    `victory | defeat | neutral | secret`.
  - If `ending: false` (default): either `choices` is non-empty (and `next` is absent/`null`), or `next` names a beat
    (or `null` only on an explicit pause/hand-off beat with `choices` empty — otherwise flagged as a dead-end beat).
- **Guards (`if`):** single-key JSON AST objects, max `32` nodes and depth `6`:
  - `{"flag": "name"}` — story flag is set
  - `{"var": ["name", op, int]}` — story integer variable comparison (`op`: `eq | ne | lt | lte | gt | gte`)
  - `{"beat_visited": "beat_id"}` — beat was entered at least once
  - `{"quest": ["quest_id", "none" | "active" | "done"]}` — reads `props.quests`
  - `{"has_item": ["item_id", count]}` — reads `props.inventory` (`count` `1..=1_000_000`)
  - `{"rep": ["target", op, int]}` — reads `props.reputation` score
  - `{"rep_tier": ["target", "tier_id"]}` — reads `props.reputation` resolved tier
  - `{"level": [op, int]}` — reads `props.rpg.level`
  - `{"stat": ["attr_or_derived", op, int]}` — reads `props.rpg` effective attribute or derived stat
  - `{"perk": "perk_id"}` — reads `props.rpg.perks`
  - `{"all": [Cond, ...]}`, `{"any": [Cond, ...]}`, `{"not": Cond}`
- **Effects (`on_enter` and choice `do`):** single-key JSON objects, max `16` per list:
  - Story state: `flag_set`, `flag_clear`, `var_set: [name, int]`, `var_add: [name, delta]` (clamped to var `[min, max]`)
  - Cross-module requests (emitted as events): `quest_start`, `quest_signal`, `dialogue: graph`, `give: [item, n]`,
    `take: [item, n]`, `learn: ability`, `rep_add: [target, delta]`, `rep_set: [target, value]`, `xp_add: amount`,
    `perk_unlock: perk_id`, `emit: event_name`
  - Presentation cues (non-simulation): `timeline: path`, `music_mood: mood`

| Limit | Cap |
|---|---|
| Max story file size | `256 KiB` (matches `specula-sdk` `Value::parse_json` cap) |
| Max story files per project | `32` |
| Max speakers per story | `64` |
| Max beats per story | `512` |
| Max caption lines per beat | `16` |
| Max choices per beat | `8` |
| Max effects per `on_enter` or `do` | `16` |
| Max condition AST nodes / depth | `32` / `6` |
| Max story flags / integer vars | `128` / `64` |
| Max `quest_hooks` entries | `32` |
| Behavioral solver state / edge budget | `4,096` states / `32,768` transitions |

### 2.3 Static and behavioral checks

`specula-fabula` runs four deterministic checks (surfaced in `project_write` validation and `story_check`):

1. **Structural and cross-file references:** checks `start`, `quest_hooks`, `next`, `speaker`, duplicate choice ids,
   ending invariants, dead ends, and — when `assets/reputation.json` or `assets/rpg.json` exist in the project —
   validates every referenced faction/NPC, tier id, attribute, derived stat, and perk id.
2. **Static graph reachability:** deterministic BFS from `start` and every `quest_hooks` target (ignoring `if` guards).
   Reports `unreachable_beat` (warning) and `unreachable_ending` (error in `story_check`, warning on draft write).
3. **Meaningless-choice detection:** on any beat with 2 or more choices, flags `meaningless_choice` (warning) when two
   or more choices share the same `next` beat and identical observable state effects (or when every choice on a beat
   converges to the same `next` with zero state changes), naming the beat and choices in plain words.
4. **Bounded `4,096`-state behavioral reachability solver:** deterministic BFS (BTree-ordered) over abstract state
   `(beat_id, flags_bitset, clamped_vars, reputation_standings, rpg_level_and_perks)` starting from story defaults,
   `assets/reputation.json` initials, and `assets/rpg.json` defaults:
   - Evaluates real `if` guards and applies real `on_enter`/`do` effects including 1-hop reputation spillover and RPG
     XP level-ups / perk unlocks.
   - External guards whose inputs live outside Story+Reputation+RPG (`has_item`, or `quest` states not driven by the
     story) are treated optimistically as satisfiable and listed in `external_guards_assumed` so the solver never emits
     false-positive unreachable errors.
   - Statically connected beats, endings, or choices that are never reached when the solver finishes within budget are
     reported as `guard_unreachable_ending` (error), `guard_unreachable_choice` (warning), or `guard_unreachable_beat`
     (warning).
   - If the budget of `4,096` states or `32,768` transitions is reached first, the solver stops cleanly, sets
     `solver_truncated: true`, and refuses to claim unvisited nodes are impossible (honest partial exploration).

---

## 3. Captions, voice-pack slots, babble synthesis, and speech honesty

### 3.1 The owner's speech honesty rule (non-negotiable)

From the owner's 2026-11-16 decision ([ROADMAP.md](../ROADMAP.md)):

- **An agent may never claim speech exists when it does not, nor fabricate speech status.** What speech a project has
  is computed solely by the engine from real files on disk / in the project store (`voice_status`).
- **No agent can hear.** An agent can measure duration, loudness (BS.1770 LUFS), true peak, and non-silence; judging
  whether speech or babble sounds good is always the human developer's by listening.
- Every spoken line is authored first as a `{key, text}` caption with optional `manner`. Audio installs *over* captions;
  removing or lacking audio always falls back cleanly to captions.

### 3.2 Voice-pack slot (`specula.voice_pack.v1`)

A studio with human recordings or externally produced audio drops a pack folder at `assets/voices/<pack>/`:

- Audio files: `assets/voices/<pack>/*.ogg` or `*.wav` (subfolders allowed; mirrored by the project store as
  `FileKind::Ogg` / `FileKind::Wav` because `voices` is in `WAV_FOLDERS`, validated by `project_binary` Vorbis/WAV
  checks, capped at `120 s` per spoken line).
- Manifest: `assets/voices/<pack>/pack.json` (mirrored and validated on write as `FileKind::VoicePack`):

```json
{
  "format": "specula.voice_pack.v1",
  "id": "en_studio",
  "locale": "en",
  "licence": "CC-BY-4.0 Studio Name (2026)",
  "source": "human_recording",
  "gain_db": 0.0,
  "lines": {
    "story.main.arrival.01": "warden/arrival_01.ogg",
    "story.main.arrival.02": { "file": "warden/arrival_02.wav", "gain_db": -1.5 }
  }
}
```

| Limit | Cap |
|---|---|
| Max voice packs per project | `16` |
| Max `pack.json` size | `512 KiB` |
| Max lines per pack | `4,096` |
| `licence` length | `1..=256` UTF-8 bytes (required, non-empty) |
| `gain_db` range | `-24.0..=12.0` dB |
| Line audio path | Relative `.ogg` or `.wav` inside `assets/voices/<pack>/` (no `..`, no drive/root) |
| Max duration per spoken line | `120 s` |

### 3.3 Zero-dep formant/prosody babble voice profiles

When a studio has no voice pack, speakers may declare a babble profile (synthesized inside `specula-audio` with zero
dependencies, deterministic per `(speaker_id, line_key, manner, seed)`):

- **Profile fields (`VoiceProfile`):**
  - `base_hz`: fundamental frequency in `70.0..=500.0` Hz (default `165.0`)
  - `timbre`: named formant preset (`warm | bright | gruff | airy | nasal | reedy`, default `warm`) or explicit
    `formants_hz: [f1, f2, f3]` (`200..=4000` Hz, `f1 < f2 < f3`)
  - `pace_sps`: syllables per second in `2.0..=9.0` (default `4.5`, aligned with the 2–7 Hz human syllable band used in
    `specula-anim`'s `expression` `talk` preset)
  - `pitch_range_st`: prosody contour excursion in `0.0..=12.0` semitones (default `3.5`)
  - `breathiness`: filtered noise ratio in `0.0..=1.0` (default `0.15`)
  - `jitter`: micro-pitch variation in `0.0..=0.5` (default `0.05`)
- **Manner modulation:** `whisper` raises breathiness and lowers voicing/level; `shout` raises level, `base_hz`, and
  pitch excursion; `urgent` accelerates `pace_sps`; `sad` slows pace with downward contour; `happy` widens rising
  contour; `angry` sharpens formant Q and adds mild saturation.
- Babble is explicitly non-language vocalisation (never translation-dependent, never reported as human or TTS speech).

### 3.4 Presentation-only lip-flap envelope for Part 5's 29-bone facial rig

Both `BabbleVoiceProvider` and `VoicePackProvider` (via lightweight RMS/syllable-band envelope extraction on the audio
worker) produce a presentation-only **`LipFlapEnvelope`**:

- Representation: monotonic sequence of `(time_s: f32, openness: f32)` samples, `time_s >= 0.0`, `openness` in
  `[0.0, 1.0]`, sampled at `30..=60 Hz`, capped at `4,096` samples (`<= 120 s`).
- Rig mapping (aligns with `crates/specula-anim/src/gen/expression.rs`, [FIGURE.md](FIGURE.md)):
  - `jaw`: `+X` pitch rotation `0°..=18°` proportional to `openness` (anatomical speech opening well within the `35°`
    full jaw ROM).
  - Optional facial bones on the 29-bone expressive rig (`mouth_l`, `mouth_r`, `brow_l`, `brow_r`, `cheek_l`,
    `cheek_r`, `eyelid_l`, `eyelid_r`, `eye_l`, `eye_r` beneath `head`): subtle mouth width/vertical modulation paired
    with the line's `manner` mapped to `expression` presets (`happy`, `angry`, `sad`, `surprised`, `neutral`).
  - On 19-bone jaw-only rigs or non-humanoid rigs without `jaw`, missing bones are skipped cleanly with zero errors.
- **Strictly presentation-only:** never writes world transforms or entity props, never enters `world_hash`, saves, or
  deterministic replays.

### 3.5 Persistent player `captions` toggle in `shell.rs`

- Built-in toggle setting `"captions"` in `specula-ludus` (`kind: "toggle"`, default `true`, `"is": "captions"` in
  `MEANINGS`, allowed on `SettingKind::Toggle`).
- Persisted in the player's per-user settings file (`Kept`, [ACCESSIBILITY.md](ACCESSIBILITY.md)): only real window
  input writes it to disk; agent changes apply for the session only and never touch the player's file.
- Bound to project shell screens as `setting.captions` (`bool`) and `setting.captions.text`.
- When `setting.captions` is `false`, `shell.rs` hides the caption/subtitle strip while keeping interactive choice
  buttons visible so a player who turns captions off is never blocked from making story or dialogue choices.

### 3.6 Honest `SpeechMode` reporting (`voice_status`)

`voice_status` scans real project story/dialogue line keys and real voice-pack manifests + verified audio files for a
requested locale (falling back along the `specula-lingua` parent locale chain) and reports one of four exact modes:

| `SpeechMode` | Meaning (computed from real project files only) |
|---|---|
| `captions_only` | No verified voice-pack audio covers any line and no speaker has a babble profile |
| `babble` | No verified voice-pack audio covers any line, and speakers use zero-dep babble profiles |
| `voice_pack` | Every referenced spoken line has a real, non-silent `.ogg`/`.wav` file in an installed voice pack |
| `mixed` | At least one line has a verified voice-pack file and at least one line falls back to babble or captions only |

The report always names `total_lines`, `voiced_count`, `babble_count`, `unvoiced_count`, up to `64` unvoiced line keys
in `unvoiced_lines`, any missing/unreadable/silent audio files (`< -70 LUFS`), and a plain-English `summary`.

---

## 4. Reputation (`specula.reputation.v1`)

**Path:** `assets/reputation.json` (`FileKind::Reputation`).
**Runtime owner:** `games/fama` (`props.reputation` single source of truth).

### 4.1 JSON schema

```json
{
  "format": "specula.reputation.v1",
  "default_bounds": { "min": -100, "max": 100 },
  "tiers": [
    { "id": "hostile",  "label": { "key": "rep.tier.hostile",  "text": "Hostile" },  "min": -100, "max": -50 },
    { "id": "wary",     "label": { "key": "rep.tier.wary",     "text": "Wary" },     "min": -49,  "max": -1 },
    { "id": "neutral",  "label": { "key": "rep.tier.neutral",  "text": "Neutral" },  "min": 0,    "max": 49 },
    { "id": "trusted",  "label": { "key": "rep.tier.trusted",  "text": "Trusted" },  "min": 50,   "max": 100 }
  ],
  "factions": {
    "watch": {
      "name": { "key": "faction.watch", "text": "The Ashen Watch" },
      "initial": 0,
      "spillover": [
        { "target": "guild", "num": -1, "den": 2 }
      ]
    },
    "guild": {
      "name": { "key": "faction.guild", "text": "The Lantern Guild" },
      "initial": 0
    }
  },
  "npcs": {
    "warden": {
      "name": { "key": "npc.warden", "text": "Warden Mirek" },
      "faction": "watch",
      "initial": 10,
      "spillover": [
        { "target": "watch", "num": 1, "den": 4 }
      ]
    }
  }
}
```

### 4.2 Invariants and caps

- **Integer bounds:** `default_bounds` defaults to `{ "min": -1000, "max": 1000 }`; all bounds lie in
  `-1_000_000..=1_000_000` with `min < max`. Every subject's `initial` lies in `[bounds.min, bounds.max]`.
- **Contiguous non-overlapping tiers:** sorted ascending by `min`, with `tiers[0].min == bounds.min`,
  `tiers[i].max + 1 == tiers[i + 1].min` for every adjacent pair, `tiers[i].min <= tiers[i].max`, and
  `tiers.last().max == bounds.max`. Every integer score resolves to exactly one tier with zero gaps and zero overlaps.
  A faction or NPC may override `bounds` and `tiers` locally, subject to the same invariant.
- **Unique subject namespace:** faction ids and NPC ids must not collide (`factions` and `npcs` share one target
  namespace). At least one faction or NPC is required.
- **1-hop rational integer `num/den` spillover:**
  - `den` in `1..=10_000`, `num` in `-10_000..=10_000`, `num != 0`, `|num| <= den` (spillover never amplifies past 1:1),
    `target != self`, and `target` must exist in `factions` or `npcs`.
  - When a direct delta `d: i32` is applied to subject `A`, `A` moves by `d` (clamped to `A`'s bounds), and each direct
    spillover `(target: B, num, den)` applies `((i64::from(d) * i64::from(num)) / i64::from(den))` (exact integer
    truncation toward zero) to `B`, clamped to `B`'s bounds.
  - **Strictly 1-hop:** spillover changes on `B` never trigger `B`'s own spillover links, preventing feedback cycles
    and guaranteeing O(k) deterministic updates.
- **World state (`props.reputation`):** `{ "format": 1, "standings": { "<subject_id>": int } }` on the actor entity,
  written solely by `games/fama`, readable by any module (`fabula`, `colloquium`, `quaestio`).

| Limit | Cap |
|---|---|
| Max file size | `256 KiB` |
| Max factions / NPCs | `64` / `256` |
| Max tiers per scale | `16` |
| Max spillover links per subject | `16` |
| Bounds range | `-1_000_000..=1_000_000` |
| Rational `den` / `|num|` | `1..=10_000` / `<= den` |

---

## 5. Optional RPG setup (`specula.rpg.v1`)

**Path:** `assets/rpg.json` (`FileKind::Rpg`).
**Runtime owner:** `games/gradus` (`props.rpg` single source of truth).
**Genre-agnostic:** no hardcoded RPG stat names — games define whatever attributes, derived stats, perks, and equipment
slots fit their genre (fantasy, sci-fi, racing crew, cosy craft, etc.).

### 5.1 JSON schema

```json
{
  "format": "specula.rpg.v1",
  "max_level": 5,
  "start_level": 1,
  "xp_curve": [0, 100, 250, 500, 900],
  "points_per_level": 2,
  "perk_points_per_level": 1,
  "attributes": {
    "grit":  { "name": { "key": "stat.grit",  "text": "Grit" },  "base": 5, "min": 1, "max": 50, "per_level": 1 },
    "focus": { "name": { "key": "stat.focus", "text": "Focus" }, "base": 4, "min": 1, "max": 50, "per_level": 0 }
  },
  "derived": {
    "max_hp": {
      "name": { "key": "stat.max_hp", "text": "Max Health" },
      "scale": 1,
      "min": 10,
      "max": 9999,
      "expr": {
        "add": [
          { "const": 50 },
          { "add": [{ "mul": [{ "var": "grit" }, { "const": 10 }] }, { "mul": [{ "var": "level" }, { "const": 5 }] }] }
        ]
      }
    },
    "crit_milli": {
      "name": { "key": "stat.crit", "text": "Crit Chance (thousandths)" },
      "scale": 1000,
      "min": 0,
      "max": 750,
      "expr": { "div": [{ "mul": [{ "var": "focus" }, { "const": 25 }] }, 2] }
    }
  },
  "perks": {
    "iron_nerve": {
      "name": { "key": "perk.iron_nerve.name", "text": "Iron Nerve" },
      "description": { "key": "perk.iron_nerve.desc", "text": "+2 Grit and unlocks Ward." },
      "min_level": 2,
      "cost": 1,
      "attr_req": { "grit": 6 },
      "bonuses": { "grit": 2 },
      "unlocks_ability": "ward"
    }
  },
  "equipment_slots": {
    "lantern": { "name": { "key": "slot.lantern", "text": "Lantern" } }
  },
  "equipment_bonuses": {
    "silver_lantern": {
      "slot": "lantern",
      "min_level": 1,
      "bonuses": { "focus": 3 }
    }
  }
}
```

### 5.2 Rules, safe derived-stat AST, and caps

- **Overflow-checked monotonic integer XP curve:**
  - `max_level` in `1..=999`, `start_level` in `1..=max_level` (a fresh actor starts at `level = start_level` with
    `xp = xp_curve[start_level - 1]`).
  - `xp_curve` has exact length `max_level`, `xp_curve[0] == 0`, strictly increasing (`xp_curve[i] < xp_curve[i + 1]`),
    every entry in `0..=1_000_000_000_000`.
  - Runtime XP additions use saturating/checked `i64` arithmetic capped at `xp_curve[max_level - 1]` (or `MAX_XP`), so
    XP can never wrap or overflow.
- **Attributes:** `1..=32` named entries, `min <= base <= max` within `-1_000_000..=1_000_000`, `per_level` in
  `-10_000..=10_000`. Effective attribute value = `clamp(base + spent + (level - start_level) * per_level + perk_bonuses + equip_bonuses, min, max)`.
- **Safe integer / fixed-point derived-stat AST:**
  - `scale` is `1` (default), `10`, `100`, or `1000` (milli-units, matching `facultas` resources). Zero floats anywhere.
  - Derived ids must not collide with attribute ids or built-ins (`level`, `xp`).
  - Allowed AST nodes (max `64` nodes, max depth `8`):
    - `{"const": i64}` (`-1_000_000_000..=1_000_000_000`)
    - `{"var": "level" | "<attr_id>" | "<derived_id>"}`
    - `{"add": [a, b]}`, `{"sub": [a, b]}`, `{"mul": [a, b]}` (all evaluated with `i64::checked_*`)
    - `{"div": [expr, divisor]}` where `divisor` is a **constant positive integer** `1..=1_000_000` (division by zero
      impossible by syntax)
    - `{"div_or": [num, den, fallback]}` (returns `fallback` when `den == 0`; division by zero impossible dynamically)
    - `{"min": [a, b]}`, `{"max": [a, b]}`, `{"clamp": [x, lo, hi]}`
  - **Zero cycles:** deterministic topological sort (Kahn's algorithm in BTree order) rejects any self-reference or cycle
    in `derived` (`derived_cycle`) and in `perks[*].requires` (`perk_cycle`) with the exact cycle path.
  - **Overflow check:** interval/checked evaluation over attribute and level bounds verifies expressions stay within
    safe `i64` limits.
- **Perks and equipment bonuses:**
  - Both `perks[*].bonuses` and `equipment_bonuses[*].bonuses` may target any declared attribute or derived stat
    (attribute bonuses feed into derived expressions; derived stat bonuses apply additively after expression
    evaluation and before clamping to `[min, max]`).
  - Unlocking a perk with `unlocks_ability` emits `facultas_learn` so `facultas` grants the ability without direct
    coupling.
  - Equipping an item in `equipment_bonuses` checks ownership via read-only inspection of `props.inventory` (when
    present), verifies `min_level` and slot existence, and recomputes `props.rpg.derived`.
- **World state (`props.rpg`):**
  `{ "format": 1, "level": int, "xp": int, "unspent_points": int, "unspent_perk_points": int, "spent": {...}, "perks": [...], "equipped": {...}, "attrs": {...}, "derived": {...} }`,
  written solely by `games/gradus`.

| Limit | Cap |
|---|---|
| Max file size | `256 KiB` |
| Max level / XP ceiling | `999` / `1_000_000_000_000` |
| Max attributes / derived stats | `32` / `64` |
| Max derived AST nodes / depth | `64` / `8` |
| Max perks / prerequisites per perk | `128` / `8` |
| Max equipment slots / bonus items | `16` / `256` |

---

## 6. Music sets (`specula.music_set.v1`)

**Path:** `assets/music_sets/<name>.json` (`FileKind::MusicSet`).
**Runtime owner:** `specula-audio` + engine `AudioService` (presentation only; never enters simulation or `world_hash`).

### 6.1 JSON schema

```json
{
  "format": "specula.music_set.v1",
  "id": "fantasy_acoustic",
  "name": "Fantasy Acoustic",
  "about": "Warm plucked strings, woodwinds and soft percussion.",
  "default_mood": "explore",
  "crossfade_s": 1.5,
  "target_lufs": -18.0,
  "lufs_tolerance_lu": 2.0,
  "peak_ceiling_dbtp": -1.0,
  "ducks": [
    { "source": "voice", "target": "music", "depth_db": 12.0, "threshold_db": -40.0, "attack_s": 0.04, "release_s": 0.35 },
    { "source": "sfx",   "target": "music", "depth_db": 4.0,  "threshold_db": -30.0, "attack_s": 0.02, "release_s": 0.25 }
  ],
  "moods": {
    "title":   { "source": "music/fantasy_title.json",   "looping": true },
    "explore": { "source": "music/fantasy_explore.json", "looping": true },
    "town":    { "source": "music/fantasy_town.json",    "looping": true },
    "tension": { "source": "music/fantasy_tension.json", "looping": true },
    "combat":  { "source": "music/fantasy_combat.json",  "looping": true, "crossfade_s": 0.6 },
    "boss":    { "source": "music/fantasy_boss.json",    "looping": true, "crossfade_s": 0.5 },
    "victory": { "source": "music/fantasy_victory.json", "looping": false, "next_mood": "explore" },
    "defeat":  { "source": "music/fantasy_defeat.json",  "looping": false, "next_mood": "title" }
  }
}
```

### 6.2 Moods, BS.1770 checks, live hot-swap, and starter sets

- **Mood map:** standard mood keys are `title`, `explore`, `town`, `tension`, `combat`, `boss`, `victory`, `defeat`;
  custom mood keys matching `[a-z][a-z0-9_]{0,31}` are also supported (1..=32 moods total).
- **Sources:** each mood's `source` is a relative path under `assets/` naming either a pattern piece (`music/*.json`,
  `FileKind::Music`) or an Ogg Vorbis stream (`music/*.ogg` or `audio/*.ogg`, `FileKind::Ogg`). Optional per-mood
  `gain_db` (`-24.0..=12.0`), `crossfade_s` (`0.0..=15.0`), `looping` (default `true`), `loop_start_frame` /
  `loop_end_frame` (`start < end`), and `next_mood` (for non-looping stings).
- **Duck rules:** `0..=4` entries validated identically to `specula_audio::DuckRule` (`target != master`, finite
  ranges; applied atomically via `Audio::apply_settings`).
- **BS.1770 LUFS & true-peak verification (`music_set_check`):** runs offline off the engine thread (capped like
  `audio_preview`: max 120 s stereo at 48 kHz per track) using `specula_audio::meter` (ITU-R BS.1770-4 gated integrated
  LUFS + 4x oversampled true peak `dBTP`):
  - Flags `missing_source` / `invalid_source` (error)
  - Flags `silent_track` when integrated LUFS is `null` or `< -70.0` (error)
  - Flags `peak_exceeded` when `true_peak_dbtp > peak_ceiling_dbtp` (error)
  - Flags `loudness_off_target` when `|integrated_lufs - target_lufs| > lufs_tolerance_lu` (warning with exact dB
    adjustment hint)
- **Live hot-swap without code edits:** editing `assets/music_sets/*.json` or any `music/*.json` / `.ogg` it points to
  re-renders/re-opens on the audio worker and crossfades smoothly via `Audio::crossfade` into the new track; switching
  the active set or mood via `music_set_play` or story `music_mood` cues requires zero Rust edits or module rebuilds.
- **Two tiny procedural starter sets (built into `specula-audio`, zero third-party deps):**
  1. `fantasy_acoustic` — plucked strings, airy woodwind pad, warm bells, frame percussion; covers all 8 standard moods.
  2. `synth_scifi` — analog saw/sine pads, pulse arpeggio, sub bass, crisp noise percussion; covers all 8 standard moods.
  Both stay comfortably inside `specula_audio::music::Cost` budgets and pass `music_set_check` at `-18.0 LUFS` ± `2.0 LU`,
  `<= -1.0 dBTP`.

| Limit | Cap |
|---|---|
| Max file size | `256 KiB` |
| Max moods per set | `32` |
| Max duck rules per set | `4` |
| `crossfade_s` | `0.0..=15.0` s |
| `target_lufs` / `lufs_tolerance_lu` | `-40.0..=-6.0` LUFS / `0.5..=6.0` LU |
| `peak_ceiling_dbtp` | `-6.0..=0.0` dBTP |

---

## 7. Zero-dependency core and modular downstream extension traits

Specula ships with **zero third-party crates** (`crates/specula/tests/zero_dep.rs`). External studios embedding Specula
crates may still plug in third-party backends (e.g. external TTS engines, middleware banks, or custom story state
stores) on their own side via three clean extension traits:

1. **`VoiceProvider` (`specula-audio`):**
   - Resolves `(speaker_id, line_key, locale, manner)` into `Option<VoicePlayback>` (`Sound` or `Box<dyn StreamSource>`
     plus optional presentation-only `LipFlapEnvelope`) and reports honest line coverage for `voice_status`.
   - Built-in implementations: `VoicePackProvider` (reads `assets/voices/<pack>/pack.json` + `.ogg`/`.wav`) and
     `BabbleVoiceProvider` (zero-dep formant/prosody synthesis).
2. **`MusicSetProvider` (`specula-audio`):**
   - Resolves `(set_id, mood)` into `Result<MusicTrack, AudioError>` (`Box<dyn StreamSource>`, `StreamParams`,
     crossfade seconds, duck rules) and enumerates available sets and moods.
   - Built-in implementation: `ProjectMusicSetProvider` (loads project `assets/music_sets/*.json` plus built-in
     `fantasy_acoustic` and `synth_scifi` starter sets).
3. **`StoryLookup` (`specula-fabula`):**
   - Read-only trait querying flags, integer vars, visited beats, quest states, item counts, reputation scores/tiers,
     RPG level/stats, and perks.
   - Lets `specula-fabula`'s condition evaluator and bounded reachability solver run purely on `specula-core` without
     depending on `World` or `specula-sdk`, while allowing downstream hosts to supply custom state backends.

---

## 8. Single source of truth and `specula-sdk`-only module boundary

Part 6 adds three reusable gameplay modules beside the M5 four (`inventarium`, `facultas`, `colloquium`, `quaestio`;
see [GAMEPLAY_MODULES.md](GAMEPLAY_MODULES.md)), plus additive backwards-compatible seams in `colloquium` and `quaestio`:

| Module (folder) | Data | World state (sole writer) | Listens to (requests / notices) | Emits (notices / requests) |
|---|---|---|---|---|
| `fabula` (`games/fabula`) | `story.json` (`specula.story.v1`) | `props.story` | `fabula_start`, `fabula_choose`, `fabula_advance`, `quaestio_started` | `fabula_started`, `fabula_beat`, `fabula_choice`, `fabula_line`, `fabula_ended`, `fabula_refused` + effect events |
| `fama` (`games/fama`) | `reputation.json` (`specula.reputation.v1`) | `props.reputation` | `fama_add`, `fama_set` | `fama_changed`, `fama_tier_changed`, `fama_refused` |
| `gradus` (`games/gradus`) | `rpg.json` (`specula.rpg.v1`) | `props.rpg` | `gradus_xp`, `gradus_spend_attr`, `gradus_unlock_perk`, `gradus_equip`, `gradus_unequip` | `gradus_xp_gained`, `gradus_level_up`, `gradus_perk_unlocked`, `gradus_equipped`, `gradus_refused`, `facultas_learn` |

- **Strict SDK-only boundary:** `games/{fabula,fama,gradus}` depend **ONLY** on `specula-sdk` (ABI v1 unchanged — no
  new C ABI opcodes required), declare `#![deny(unsafe_code)]`, and carry the identical simulation `clippy.toml`.
- **Single source of truth:** runtime story progress, reputation standings, and RPG progression live solely in entity
  `props.{story,reputation,rpg}` (each carrying `"format": 1`), so saves, undo, journal replay, and `world_hash`
  capture them automatically. Other modules may read another module's `props.*`, never write them.
- **Forged-notice refusal:** every listener credits `<module>_<what>` notices only when `Event::from` equals
  `<module>`; forged notices are ignored and answered with `<listener>_refused {code: "forged"}`.
- **Additive seams in `colloquium` and `quaestio`:**
  - `colloquium` optionally accepts `rep`, `rep_tier`, `level`, `stat`, `perk` in `if` guards (read-only over
    `props.reputation` / `props.rpg`), optional `manner` on dialogue lines, and optional `rep_add`, `xp_add`,
    `story_start` in `do` effects. Existing `specula.colloquium.v1` files behave identically.
  - `quaestio` optionally accepts `rep_add` and `xp_add` in quest `rewards`, emitting `fama_add` / `gradus_xp`. Existing
    `specula.quaestio.v1` files behave identically.
- **Schema lock (golden round-trip tests):** because gameplay modules cannot depend on `specula-fabula`, workspace
  tests load shared valid and invalid golden JSON fixtures through both `specula-fabula` and `games/{fabula,fama,gradus}`
  and assert identical acceptance, rejection, tier/spillover outputs, and derived-stat results.

---

## 9. Plain-English diagnostics contract and MCP tools

### 9.1 Plain-English diagnostics for non-technical developers

Every diagnostic (`specula_fabula::Problem` and audio/music checks) carries structured fields for agents (`file`,
`severity`, `code`, `at`, `message`, optional `hint`, optional `offset`) AND writes `message` in plain words a
non-technical developer can act on immediately without knowing JSON Schema jargon:

- *"Ending 'secret_escape' can never be reached: no path from the start beat leads there."*
- *"Choice 'bribe_guard' and 'threaten_guard' on beat 'gate' both go to 'cell' with no different effect."*
- *"Line 'story.main.arrival.01' has no voice file in pack 'en_studio' — players will see captions only."*
- *"Music mood 'combat' measures -11.2 LUFS (target -18.0 ± 2.0 LUFS); reduce gain_db by about 6.8 dB."*

### 9.2 MCP tool surface

All analysis and audio-measurement work runs off the engine thread ([WORKERS.md](WORKERS.md)); every argument has a
schema bound and every response a ceiling ([TOOLS.md](TOOLS.md)).

| Tool | Family | Authority (`authority::access`) | Purpose and key response fields |
|---|---|---|---|
| `story_check` | `story` | `ReadOnly` | Validates all `assets/story/*.json`, `assets/reputation.json`, and `assets/rpg.json` together; runs static reachability, meaningless-choice detection, and the 4,096-state behavioral solver. Returns `ok`, `summary`, `stories_checked`, `endings_total`, `endings_reachable`, `solver_states_explored`, `solver_truncated`, `problems` (max 100). |
| `voice_status` | `story` | `ReadOnly` | Reads real project files (`assets/story/*.json`, `assets/voices/*/pack.json`, `.ogg`/`.wav`) for `locale` (default project locale). Returns honest `mode` (`captions_only \| babble \| voice_pack \| mixed`), `total_lines`, `voiced_count`, `babble_count`, `unvoiced_count`, `unvoiced_lines` (max 64), `packs_found`, `summary`, `problems`. Never accepts agent-claimed speech. |
| `music_set_check` | `audio` | `ReadOnly` | Validates one or all `assets/music_sets/*.json` (and optional built-in starter sets) and measures per-mood BS.1770 integrated LUFS + true peak `dBTP` offline (bounded like `audio_preview`). Returns `ok`, `summary`, per-mood metrics, and `problems`. |
| `music_set_play` | `audio` | `Lead` (reads open; live changes lead) | Plays or crossfades a mood from a project or starter music set on `AudioService` (`set`, `mood`, optional `crossfade_s`, `stop`), applying its duck rules without touching code or simulation state. |
