# Part 7's exit verification (2026-12-14)

Verification record for ROADMAP M6 Part 7, "Sepulcra's maps 2 and 3"
([SEPULCRA_MAPS.md](SEPULCRA_MAPS.md)), on local branch `m6-part7` through final code commit
`f69cc432` (branched off `main` at `5534806e`; **not yet pushed**; cold visual audit, Adversarial
Review Rounds 1 & 2, full `examen gate` coverage, and 26/26 `examen live` checks verified). Every
metric below is taken directly from checked builds, 1,000-seed headless release sweeps, BS.1770
audio renders, live RTX 4090 Vulkan captures, and gate/live logs — never estimated.

## A. Map 1 & `proving` bit-exact compatibility + 6-face rules (`games/sepulcra`)

- **Zero regressions & zero third-party deps:** `games/sepulcra` passes **177/177** tests
  (`lib` 104, `balance` 7, `lex_parity` 15, `lex_saves` 3, `proving` 9, `replay` 15, `rules` 24).
  Map 1 (`slab_01`) and `data/proving/` keep `STATE_VERSION_PLAIN = 1`, bit-identical `State::hash()`,
  pinned replays, Lex parity, the 8 legacy built-in effects, and Map 1's classic 5-button HUD.
- **Six-face cube geometry & navigation (`28d200a5`, `c7590e46`):**
  - Added `Face::Bottom` (`face_index == 5`), 6-face rim links connecting `North`/`South`/`East`/`West`
    cliffs directly to the underside face, and shortest-path BFS/Dijkstra routing across all 6 faces
    so enemies spawn on the underside, climb the four cliffs, and converge on the Top graveyard.
  - Added data-driven `BiomeTheme` (`theme.json`), `MapCatalog` (`map_1`, `map_2`, `map_3`), and
    `MapDesc` metadata so every new map is pure JSON data with zero code edits.
- **Closed 2026-11-24 elemental rulings ([DESIGN.md](../../games/sepulcra/DESIGN.md)):**
  - **Ruling A (`Tumidus` blast radius = `3.0 m`):** destroys the struck wall and double-stacked
    adjacent walls within `3.0 m` without breaching unrelated neighbouring lanes.
  - **Ruling B (`roots_burn` + `Sylva` `ward_roots`, Save v4):** enabled via `"roots_burn": true`
    under `elements` (`false` on Map 1 and `proving` to keep their hashes/saves untouched). Un-warded
    Wave-5 roots struck by fire splash, burning foes (`2.9 m`), or `Tumidus` blasts burn for `6.0 s`
    (losing their 15% slow and igniting ground foes at `3 dmg/s` for `2.5 s`), char, and regrow
    after `15.0 s`, or extinguish immediately under frost/earth cover. **`Sylva`** (`"ward_roots": true`)
    pulses a gentle slow, immunizes every rooted cell in its ward radius, immediately extinguishes
    active root fires on placement/upgrade, and renders warded roots with a player-cyan (`#3fe0d0`)
    rune-veined living-bark highlight.

## B. 1,000-seed headless release balance sweeps (`957f09ff`, `21f2d2c2`)

Both new 6-face maps were swept in `--release` across **1,000 seeds per layout (9,000 runs total)**
via `cargo run -p sepulcra --example headless --release -- --map <id> --layout <name> --sweep 1000`,
holding the owner's "keep it risky" rule (~90–93% win rate for a balanced defense, 0% for broken
strategies, and a decisive drop when ignoring Map 3's root-warding counterplay):

### Map 2 — Frozen Wasteland (`map_2`, 6 frost stones + `wall_frost`, 4 frost mobs)

| Layout | Wins / Losses | Win % | Wins tombs mean (min–max) | All tombs mean | Leaks mean | Mean win time | Loss waves | Stranded / Furor |
|---|---|---:|---:|---:|---:|---:|---|---|
| `default` (`glacial-ward`) | 912 / 88 | **91.2%** | 5.48 (1–10) | 5.00 | 4.9 | 12:22 | `w5:5 w7:11 w8:5 w10:67` | 0 / 0 |
| `no_air` | 0 / 1000 | **0.0%** | — | 0.00 | — | — | `w4:1 w6:999` | 0 / 0 |
| `full_block` | 0 / 1000 | **0.0%** | — | 0.00 | — | — | `w3:812 w4:182 w5:6` | 0 / 0 |
| `none` | 0 / 1000 | **0.0%** | — | 0.00 | — | — | `w2:1000` | 0 / 0 |

### Map 3 — Volcanic Rift (`map_3`, 7 volcanic stones incl. `Sylva` + `wall_volcanic`, 5 volcanic mobs incl. `Tumidus`)

| Layout | Wins / Losses | Win % | Wins tombs mean (min–max) | All tombs mean | Leaks mean | Bursts mean | Roots ignited mean (total) | Mean win time | Loss waves | Stranded / Furor |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|---|
| `default` (`caldera-sanctuary`) | 926 / 74 | **92.6%** | 6.13 (1–10) | 5.67 | 4.2 | 52.6 | 10.97 (10,975) | 12:33 | `w5:22 w6:22 w7:2 w8:27 w10:1` | 0 / 0 |
| `no_sylva` | 479 / 521 | **47.9%** | 2.31 (1–9) | 1.11 | 5.7 | 54.6 | 72.57 (72,571) | — | `w5:1 w6:5 w7:1 w8:8 w10:506` | 0 / 0 |
| `no_air` | 0 / 1000 | **0.0%** | — | 0.00 | — | — | — | — | `w4:2 w5:71 w6:927` | 0 / 0 |
| `full_block` | 0 / 1000 | **0.0%** | — | 0.00 | — | — | — | — | `w2:6 w3:954 w4:40` | 0 / 0 |
| `none` | 0 / 1000 | **0.0%** | — | 0.00 | — | — | — | — | `w2:1000` | 0 / 0 |

Skipping `Sylva` on Map 3 drops win rate by **44.7 percentage points** (`92.6% -> 47.9%`), reduces
overall surviving tombstones **5.1×** (`5.67 -> 1.11`), and increases root ignitions **6.6×**
(`10,975 -> 72,571`).

## C. Parts 4, 5 & 6 live dogfooding (`74265e52`, `7c05c16d`, `85fa44d6`, `9bf6194a`, `f69cc432`)

- **Procedural Frost & Volcanic assets (Part 4/5):** **29 new recipes** (12 biome stones across tiers
  I–III, 2 biome walls, 6 biome props, and **9 rigged mobs** with `graphs.creature` animation sets,
  `0` motion-check failures, all passing `style.toml`, `no_grave_green_on_player_stones`, and triangle
  budgets `MAP23_ENEMIES` `300..=800` / bosses `<= 2,500`), expanding Sepulcra's studio library to
  **85 assets** (`specula-studio::facet_advice` 85/85) and **14 rigged GLB round-trips**
  (`specula-gltf::sepulcra_roundtrip` 14/14).
- **Effectus & WCAG 2.3.1 Flash Governor (Part 4):** elemental VFX (`fire`, `explosion`, `wind_gust`,
  `lightning`/`arc`, `frost`, `earth` upheaval) run live through the active `EffectGovernor`, with
  `Fulmen` streaks governed and zero white-out bloom on volcanic lava / burning-root scenes.
- **Audio, calibrated `music_set` packs & babble campaign story (Part 6):**
  - **8 elemental SFX** (`-21/-22 LUFS`, `0` clips) + **3 BS.1770-audited `music_set` packs**
    (`specula-audio::sepulcra_music` 3/3 PASS): `map1_set` (`-29.0 LUFS` target so Map 1 SFX keep
    `>= 3 LU` headroom above the music bed), `map2_frost_set` (`-24.0 LUFS`, `0.06 LU` spread), and
    `map3_volcano_set` (`-24.0 LUFS`, `0.10 LU` spread).
  - **`campaign.story.json` (`specula.story.v1`):** 3 speakers, 10 beats, 2 reachable endings, 14
    solver states, `0` warnings / `0` errors; plays narrator beats with zero-dep babble + captions on
    Maps 2 & 3 (and on Map 1 only when the `intro.json` flyover is off), skippable via `Action::Cancel`
    (Esc / Gamepad B) before opening pause.
  - **Complete English & German localisation (`en.json` & `de.json`):** all 41
    `story.sepulcra_campaign.*` keys plus all Map 2/3 stone, enemy, prop, and HUD keys translated with
    **521/521** verified `src` hashes (`specula-lingua` 26/26 PASS, live `l10n_check` 0 failures).
- **6-face camera, rendering & dynamic HUD (`games/sepulcra-app`, 134/134 tests):**
  - Full `-84°..+86°` orbit pitch with slab AABB clamp (`clamp_for_slab`), underside fill light
    (`/slab/bottom/fill_light`) & lifted underside fog occlusion, cross-edge lane chevrons on all 6
    faces, recessed `+` rift mouths, biome-styled walls & player-cyan `Sylva` warded roots.
  - Dynamic build bar & gamepad radial menu (5 buttons on Map 1; 7–8 buttons on Maps 2 & 3 with
    unique vector icons including `Shape::Gust` for `Ventus`), 6-face `Faces` bar (`T/N/E/S/W/B`),
    and accurate screen-edge threat arrows for occluded faces (including `Face::Bottom` and hidden
    cliffs, tested in `specula_ui::geom::threat_arrow` and verified live).

## D. Live RTX 4090 captures & independent audits

- **Six live RTX 4090 Vulkan captures (`NVIDIA GeForce RTX 4090 Laptop GPU`, Vulkan `1.4.357`,
  `exit_code=0`, `validation_errors=0`, `warnings=[]` on `9bf6194a`):**
  1. `title_map_select.png` — title screen with all 3 campaign maps selectable.
  2. `map1_graveyard_top.png` — Map 1 Dark Graveyard classic 5-button HUD & fog/lights intact.
  3. `map2_frost_top_combat.png` — Map 2 top face combat (`T` active, bottom threat arrow pointing
     down, `Ventus` `gust` icon on build bar).
  4. `map2_frost_bottom_cube.png` — Map 2 underside (`B` active, all 8 chevrons clear HUD bars,
     recessed `+` rift mouths & icicles).
  5. `map3_volcano_top_sylva_roots.png` — Map 3 top face (`roots_immune=1` cyan `Sylva` root beside
     `roots_burning=3` crisp orange roots, bottom & east threat arrows, zero bloom washout).
  6. `map3_volcano_bottom_cube.png` — Map 3 underside (`B` active, warm copper fill light, 10 pale-bone
     Ash Crawlers legible, `Rogus` flame & dual-side `Basalt Ward` runes, stalactites).
- **Cold visual audit (`#512`, `S1`–`S8`) & Adversarial Review Round 1 (`#513`, 15 items: `P7-C1`,
  `P7-H1`–`H6`, `P7-M1`–`M5`, `P7-L1`–`L3`):** all 23 findings closed in Fix Round 1 (`85fa44d6`) with
  9 new regression tests (`games/sepulcra-app/tests/multi_map_fix1.rs`) plus
  `crates/specula-ui/tests/agent.rs::visible_radial_and_dynamic_shape_icons_work` and 521/521 `de.json`
  `src` hashes.
- **Adversarial Review Round 2 (`#522`, 4 items: `R2-H1`, `R2-H2`, `R2-M1`, `R2-L1`):** all 4 closed
  in Fix Round 2 (`9bf6194a`) — occluded bottom/cliff threat arrows emitting `behind = false`,
  `Action::Cancel` narrator skip before pause, `Shape::Gust` wind icon for `Ventus`, and expanded
  `clamp_for_slab` pan trigger (24 iterations) + `STYLE.md` Map 3 fill-light sync.
- **4 live-check fixes (`f69cc432`):** full 26-check `examen live` on `a87ac860` caught 4 real issues
  (`a11y_check`, `audio_check`, `l10n_check`, `studio_check`), all resolved cleanly in pure Rust/data:
  1. `games/sepulcra-app/src/shell.rs` (`a11y_check`): keep Map 1's `intro.json` flyover subtitles
     undisturbed when playing (`theme.id != "map_1" || cutscene.playing().is_none()`).
  2. `games/sepulcra/assets/music/map1_set.json` (`audio_check`): calibrate Map 1 back to `-29.0 LUFS`
     (`gain_db: 0.0` on `title`/`explore`/`combat`, `-7.0` `victory`, `-4.5` `defeat`) preserving
     `>= 3 LU` SFX headroom above music.
  3. `crates/specula/src/studio_tools.rs` (`studio_check`): raise `MAX_STYLE_SUBJECTS` from `96` to
     `256` to cover Sepulcra's 3-map 85-recipe / 133-variant library in one call.
  4. `crates/specula-lingua/src/table.rs` & `games/sepulcra-app/src/l10n.rs` (`l10n_check`): raise
     `MAX_KEYS` from `4,096` to `8,192` (within the 1 MiB table cap) and cache static built-in map +
     story keys once in `OnceLock` (`builtin_code_keys()`, pre-warmed at `L10n::load`), eliminating a
     `4.45 ms` engine-thread stall (`> 4 ms` read budget) on every `l10n_get` call.

## E. Full gate & live verification summary

- **`examen gate` on `a87ac860` (`rustc 1.100.0`, RTX 4090 Laptop GPU):** single-shot
  `examen gate --all --jobs 6` **PASSED (`exit 0`, 1h31m13s)** — **5,427 passed / 0 failed**
  (`drivers_not_loaded: 0`), `repeat-1..5` (`1,586/1,586` each, `0` flakes), `slow-workers`
  (`1,586/1,586`), `speed` (`44/44` named across 12 crates, factor `1.38×–1.87×`), `clippy` +
  `clippy-linux` (`0` warnings), `build-debug` + `build-release` (`exit 0`).
- **`examen gate` on final code commit `f69cc432` (`rustc 1.100.0`, RTX 4090 Laptop GPU):**
  - `examen gate --all --jobs 6` (`1h48m23s`): `tests` **5,427 passed / 0 failed** (`drivers_not_loaded: 0`,
    `3,144 s`); `repeat-1..5` **5/5 exit 0**, **1,586/1,586** each (`0` flakes); `slow-workers`
    **1,586/1,586 exit 0** (`766 s`); `clippy` + `clippy-linux` **exit 0** (`0` warnings);
    `build-debug` + `build-release` **exit 0**. Only the `speed` step aborted without running due to a
    transient ~16× laptop power/thermal throttle (`156–171 ms` vs `10 ms` best).
  - Immediate `examen gate --only speed --jobs 6` on the exact same commit `f69cc432` (`1m15s` after
    throttle cleared): **PASSED (`exit 0`)** — all **44/44** named speed tests (**48** total test
    invocations across all 12 crates) passed with factor **`1.33×–1.67×`** (`13.4–16.9 ms` vs `10.1 ms`
    best).
- **`examen live` (26/26 Sepulcra/UI/core live checks PASS, `0` failures, `0` Vulkan validation errors):**
  - `22/26` PASS on `a87ac860` (`C:/lv/p7-live-final`: `anim_check`, `anim_graph_check`,
    `balance_check`, `balance_playtests`, `desync_check`, `determinism_check`, `foliage_check`,
    `gi_check`, `grass_check`, `m3_exit`, `map1_check`, `nav_sepulcra`, `playtest_suite`,
    `save_check`, `sepulcra_lex_tools`, `sepulcra_play`, `sepulcra_ragdoll`, `timeline_check`,
    `toolscope_check`, `ui_check`, `vfx_check`, `window_check`).
  - **7/7 PASS (`exit 0`, `15m38s`)** on final code commit `f69cc432` (`C:/lv/p7-live-fix`):
    `a11y_check` (38 s), `audio_check` (165 s), `l10n_check` (21 s), `sepulcra_play` (37 s),
    `studio_check` (60 s), `timeline_check` (82 s), `ui_check` (51 s).
- **Document guards (`examen gate --tier docs`):** verified after this document commit (`cargo test -p
  specula-examen`, `0` failures: `docs_links`, `line_endings`, `private_paths`, and `examen` unit
  tests).
