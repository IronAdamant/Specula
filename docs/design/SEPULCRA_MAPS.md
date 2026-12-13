# Sepulcra: Multi-Map & 6-Face Cube Specification

Status: **approved design, 2026-12-13** (M6 Part 7). Companion to [games/sepulcra/DESIGN.md](../../games/sepulcra/DESIGN.md) and [games/sepulcra/STYLE.md](../../games/sepulcra/STYLE.md).

## 1. Scope and Closed Design Decisions (2026-12-13)

1. **Map 1 (`slab_01`) stays untouched.** Map 1 remains the classic 5-face (top + 3 cliffs + south gorges), 4-stone Dark Graveyard. Its `content_hash`, pinned replay hashes, `STATE_VERSION_PLAIN = 1` save bytes, Lex parity suite (`tests/lex_parity.rs`), and 8 pinned legacy VFX effects (`crates/specula/src/effectus.rs`) are preserved bit for bit. `Content::proving()` likewise keeps its exact `content_hash` and state hashes.
2. **Closed Open Decision A (`Tumidus` blast radius):** Locked at **`3.0 m`**. A `Tumidus` detonation destroys the struck wall and adjacent double-stacked walls within `3.0 m` without breaking unrelated neighbouring lanes.
3. **Closed Open Decision B (Fire on Wave-5 Nature Roots + `Sylva` sanctuary ward):**
   - On maps enabling `"roots_burn": true` (Map 3 Volcanic Rift; `false` on Map 1, `data/proving/`, and Map 2), Wave-5 nature roots can catch fire from fire splash (`Rogus`), burning enemies (`cell_reach_m = 2.9 m`), or `Tumidus` blasts.
   - Burning roots lose their 15% slow for `root_burn_s` (`6.0 s`) and ignite ground enemies within `cell_reach_m` (`2.9 m`) at `catch_dps` (`3 dmg/s`) for `catch_s` (`2.5 s`), then char to soot (no slow) and regrow after `root_regrow_s` (`15.0 s`). Frost or earth cover extinguishes a burning root immediately back to `Normal`.
   - New Latin-named sanctuary stone **`Sylva` (the Verdant Ward)** carries `"ward_roots": true`: it pulses a gentle entangling slow and **immunizes every rooted cell within its tier range (and `edge_reach_m` across shared rims) against fire ignition**, immediately extinguishing any burning root inside its radius when placed or upgraded.
   - Immunized roots render with a player-cyan emissive rune-veined living-bark highlight (`#3fe0d0` veins over `#2a8f7a` emerald bark), unmistakably distinct from normal roots (`#5a4632`), burning orange roots (`#ff7a1f`), and charred soot (`#1e1c1b`), readable at 40 m and colorblind-safe under `vision.json`.
4. **Maps 2 & 3 as 6-face cubes:** Map 2 (Frozen Wasteland) and Map 3 (Volcanic Rift) use all 6 faces (`Top`, `North`, `East`, `South`, `West`, `Bottom`) with biome-distinct stone and creature rosters, driven purely by map data (`map.json`, `stones.json`, `enemies.json`, `waves.json`, `theme.json`) so future maps (Maps 4–20) require zero Rust changes.

---

## 2. Six-Face Cube Geometry and Rim Links

### 2.1 Faces and Coordinate Frame

`sepulcra::map::Face` enumerates all six faces in deterministic id order:

| Variant | Discriminant | `name()` | `is_cliff()` | `is_bottom()` | Outward Normal | Surface Position (`Pos`, mm) |
|---|---|---|---|---|---|---|
| `Face::Top` | `0` | `"top"` | `false` | `false` | `+Y` | `(col_x(c), 0, row_z(r))` |
| `Face::North` | `1` | `"north"` | `true` | `false` | `-Z` | `(col_x(c), -(r * h + h/2), -half_z)` |
| `Face::East` | `2` | `"east"` | `true` | `false` | `+X` | `(+half_x, -(r * h + h/2), row_z(c))` |
| `Face::South` | `3` | `"south"` | `true` | `false` | `+Z` | `(col_x(c), -(r * h + h/2), +half_z)` |
| `Face::West` | `4` | `"west"` | `true` | `false` | `-X` | `(-half_x, -(r * h + h/2), row_z(c))` |
| `Face::Bottom` | `5` | `"bottom"` | `false` | `true` | `-Y` | `(col_x(c), -depth_mm, row_z(r))` |

Where `h = cliff_row_mm`, `col_x(c) = -half_x + c * cell_mm + cell_mm / 2`, `row_z(r) = -half_z + r * cell_mm + cell_mm / 2`, and `depth_mm = cliff_rows * cliff_row_mm`.

### 2.2 Optional `"bottom"` Grid Schema & Legend

Map JSON accepts an optional `"bottom"` key alongside `"top"` and `"cliffs"`:

- Absent in `slab_01.json` (Map 1 keeps 4 faces and 760 cells).
- When present:
  - Must match `"top"` dimensions (`top_rows × top_cols`), with `col` running west-to-east (`+X`) and `row` running north-to-south (`+Z`) — matching `Face::Top` so `(c, r)` aligns directly beneath `top:c,r`.
  - At least one cliff face must be present, and all present cliff faces must share the same row count `cliff_rows`, defining a flat underside plane at `y = -depth_mm`.

**Bottom face legend (`CellKind::from_bottom`):**

| Char | `CellKind` | Role on `Face::Bottom` |
|---|---|---|
| `#` | `Fragment` | Buildable stone fragment on the underside (carved stones hang along `-Y`) |
| `.` | `Fissure` | Walkable flat lane on the underside (accepts player walls and `Saxum` rubble) |
| `j` | `Jump` | Lane-jump point on the underside (paired 2 cells apart across one unwalkable cell; accepts walls/rubble) |
| `B` | `Base` | Underside climber spawn (`climbers_only = true`) |
| `S` | `Gorge` | Underside spawn (`climbers_only = true`, since every path to the Top graveyard ascends a cliff) |
| `x` | `Void` | Broken-away void |

Walking on `Face::Bottom` uses full ground speed (`speed_mps`); `climb_speed` applies only when traversing cliff cells (`cell.face.is_cliff() && cell.kind.is_climb()`).

### 2.3 Seamless Rim Links

1. **Top ↔ Cliff (`row = 0` of each cliff):** unchanged. Every walkable cliff cell at `(c, 0)` must meet a walkable Top rim cell, linked with exact 3D Euclidean cost `sqrt((cell_mm/2)^2 + (cliff_row_mm/2)^2)` (`1600 mm` for `2.0 m` cells and `2.5 m` cliff rows):
   - `north:c,0` ↔ `top:c,0`
   - `south:c,0` ↔ `top:c,top_rows-1`
   - `east:c,0` ↔ `top:top_cols-1,c`
   - `west:c,0` ↔ `top:0,c`
2. **Cliff ↔ Bottom (`row = cliff_rows - 1` of each cliff, when `"bottom"` is present):** whenever BOTH the cliff's bottom-row cell `a` and the matching Bottom rim cell `b` are `walkable(true)`, a symmetric link `(a, b)` is added with the same exact 3D Euclidean cost (`1600 mm`):
   - `north:c,cliff_rows-1` ↔ `bottom:c,0`
   - `south:c,cliff_rows-1` ↔ `bottom:c,top_rows-1`
   - `east:c,cliff_rows-1` ↔ `bottom:top_cols-1,c`
   - `west:c,cliff_rows-1` ↔ `bottom:0,c`

### 2.4 3D Range, Cross-Face `edge_reach_m`, and Muzzle Origin

A stone on cell `c` hits a ground enemy on face `f` when:
1. `c.pos.dist2(e.pos) <= range^2` (exact 3D millimetre distance), AND
2. Either `f == c.face`, OR `map.rim_distance(c.pos, c.face, f) <= Some(rules.edge_reach)`.

`Map::rim_distance(pos, face, other)`:
- `(Top, North/South/East/West)` and `(Cliff, Top)`: unchanged.
- `(Bottom, North) -> Some(pos.z + half_z)`
- `(Bottom, South) -> Some(half_z - pos.z)`
- `(Bottom, East) -> Some(half_x - pos.x)`
- `(Bottom, West) -> Some(pos.x + half_x)`
- `(Cliff, Bottom) -> Some(pos.y + depth_mm)`
- `(Top, Bottom)`, `(Bottom, Top)`, and `(Cliff_a, Cliff_b)`: `None` (Top and Bottom never reach directly through the cube core).

Projectiles and lightning originating from a stone on `Face::Bottom` spawn at `c.pos.up(-1500)` (`y = -depth_mm - 1.5 m`, outward along `-Y`) rather than inside the cube body.

### 2.5 Spawns, Pathing, Validation, `Furor`, and ASCII Rendering

- **Spawns and `"from"` selectors in `waves.json`:**
  - `"gorges"` selects Top-face non-climber spawns (`face == Top && !climbers_only`).
  - `"cliffs"` selects cliff-face spawns (`face.is_cliff()`).
  - `"bottom"` selects underside spawns (`face == Bottom`).
  - `"ground"` selects all ground spawns across all faces; `"air"` selects flyer ring entries; explicit spawn names (e.g. `"bottom_south"`) work as before.
  - All `Face::Bottom` spawns set `climbers_only = true`, so non-climbing walkers are refused by content validation.
- **Flow fields & validation:** `Fields::build` (`open`, `open_leaps`, `breach`) runs Dijkstra over all cells across all 6 faces. `Map::check_reachable` guarantees every spawn on Top, Cliffs, and Bottom reaches the graveyard; `check_summons` guarantees every cell a summoner can reach across all 6 faces lets its summons reach the graveyard; `Content::run_bound` measures the longest open path across all 6 faces so `Furor` holds on 6-face maps.
- **ASCII box net (`Map::ascii_with`):** When `"bottom"` is absent (Map 1), output is byte-for-byte unchanged. When `"bottom"` is present, rows `B0..B(N-1)` print below the south cliff aligned with the top/cliff column indices, followed by the bottom legend line.

---

## 3. Burning Wave-5 Roots and `Sylva` (`ward_roots`)

### 3.1 Content Schema (`stones.json`)

Under `"elements"` (all optional, preserving Map 1 and `data/proving/` compatibility):

| Field | Type | Default | Range | Meaning |
|---|---|---|---|---|
| `roots_burn` | `bool` | `false` | — | Enables root ignition, burning, charring, and regrowth |
| `root_burn_s` | `f64` | `6.0` | `0.1..=600.0` | Duration a root burns before turning to char (`180` ticks at 30 Hz) |
| `root_regrow_s` | `f64` | `15.0` | `0.1..=600.0` | Duration charred soot takes to regrow (`450` ticks at 30 Hz) |

Under each stone's `tiers[t]` (requires `"elements"` object):

| Field | Type | Default | Meaning |
|---|---|---|---|
| `ward_roots` | `bool` | `false` | Passive sanctuary aura: immunizes rooted cells within this tier's `range_m` (and `edge_reach_m` across rims) against fire |

**Hash-isolation rule:** `content_hash` writes `"roots_burn"` + `(root_burn_ticks, root_regrow_ticks)` ONLY when `elements.roots_burn == true`, and writes `"ward_roots"` + per-tier flags ONLY when at least one tier has `ward_roots == true`. Map 1 and `data/proving/` hashes are 100% unchanged.

### 3.2 Simulation State, Events, and Queries

- `pub enum RootVisual { None, Normal, Immune, Burning, Charred }`
- `State::root_visual(&self, cell: CellId) -> RootVisual`
- `State::is_root_immune(&self, cell: CellId) -> bool`
- `Event::RootIgnited(CellId)` — emitted when an un-immunized rooted cell catches fire.
- `Event::RootExtinguished(CellId)` — emitted when a burning root goes out (placed/upgraded `ward_roots` stone, frost/earth cover, burn duration expiring to char, or its rooting stone being sold).

### 3.3 Deterministic Rules (`roots_burn == true`)

| State | 15% Root Slow? | Ignites Ground Enemies? | Transitions |
|---|---|---|---|
| `None` | No | No | Becomes `Normal` (or `Immune` if in a `ward_roots` radius) when nature wakes (wave `>= from_wave`) and a tier `>= min_tier` stone stands within `nature.radius_m` on the same face |
| `Normal` | **Yes** | No | Becomes `Immune` if a `ward_roots` stone covers it; becomes `Burning { until: tick + root_burn_ticks }` (emitting `RootIgnited`) if heated by fire splash (`t.el.burn > 0`), a burning enemy within `elements.cell_reach_m` (`2.9 m`) on a spread step, or a `Tumidus` blast within `burst.radius_m` (`3.0 m`), unless covered by frost/earth |
| `Immune` | **Yes** | No | Cannot ignite; reverts to `Normal` if the last `ward_roots` stone covering it is sold |
| `Burning` | **No** | **Yes** (within `cell_reach_m` = `2.9 m`, `catch_dps` = `3 dmg/s` for `catch_s` = `2.5 s`, on spread steps) | Immediately extinguished to `Immune` if a `ward_roots` stone is placed/upgraded covering it (emitting `RootExtinguished`); immediately extinguished to `Normal` if frost (`Gelu`) or earth (`Saxum`) covers the cell (emitting `RootExtinguished`); at `tick >= until`, transitions to `Charred { regrow_at: tick + root_regrow_ticks }` (emitting `RootExtinguished`) |
| `Charred` | **No** | No | Cannot re-ignite; at `tick >= regrow_at`, regrows cleanly to `Normal` (or `Immune` if within a `ward_roots` stone's radius) |

- **Furor (`World::can_hold`):** enemies in furor still ignore root slows as before; fire damage from burning roots is damage and still applies.
- **Selling a rooting stone:** if a cell ceases to be rooted, any `root_fire` entry on it is cleared (emitting `RootExtinguished` if it was burning), preserving the invariant that `root_fire` only holds rooted cells.

### 3.4 Save Format (`STATE_VERSION = 4`)

- `STATE_VERSION_PLAIN = 1`: non-elemental maps (Map 1). Written byte-for-byte identically to before.
- `STATE_VERSION_2 = 2` and `STATE_VERSION_3 = 3`: older elemental saves (still read cleanly; `root_fire` starts empty).
- `STATE_VERSION = 4`: current elemental save format. Appends the ordered `BTreeMap<CellId, RootFire>` (`u32 len`, per entry: `u16 cell`, `u8 tag` (`1` = Burning, `2` = Charred), `u32 tick`) ONLY when `content.rules.elements.roots_burn == true`. Load validates every cell id, tag, tick bound (`<= MAX_COUNTER`), that every `root_fire` cell is rooted, and that no `Burning` cell is fire-immune.

---

## 4. Data-Driven `BiomeTheme` (`theme.json`) and `MapCatalog`

### 4.1 `theme.json` Schema (`sepulcra::theme::BiomeTheme`)

Every field is strictly validated on load (`Obj::only`, hex `#RRGGBB` colors, numeric ranges). `BiomeTheme` is presentation/audio/story metadata and is **excluded from `content_hash` and `State::hash`**.

```json
{
  "id": "map_1",
  "name": "The Graveyard",
  "subtitle": "I · Shattered Slab",
  "story_beat": "map_1_intro",
  "music_set": "music/map1_set.json",
  "sky": {
    "top": "#0b1020",
    "horizon": "#2a3448",
    "void": "#06080e",
    "light_color": "#d0d9f0",
    "disc_color": "#c9d6ff",
    "light_dir": [0.75, 0.5, 0.4330127],
    "light_intensity": 0.55
  },
  "ambient": { "color": "#2f3850", "intensity": 1.7 },
  "fill": { "color": "#2a3448", "intensity": 0.25 },
  "fog": {
    "color": "#2a3448",
    "start_y": -14.0,
    "end_y": -30.0,
    "density": 0.08,
    "falloff": 0.35,
    "sun_scatter": 0.15
  },
  "grade": {
    "exposure": 1.0,
    "saturation": 0.8,
    "vibrance": -1.0,
    "bloom": 0.6,
    "bloom_threshold": 1.0,
    "lift": [-0.01, -0.004, 0.012],
    "gain": [1.03, 1.0, 0.97],
    "vignette": 0.25
  },
  "slab": {
    "top": "#5b6470",
    "cliff_a": "#3d434d",
    "cliff_b": "#4a515c",
    "fissure": "#262a31",
    "bottom": "#353b45",
    "graveyard": "#a7a39a",
    "chalk": "#d6d2c4",
    "root_normal": "#5a4632",
    "root_immune": "#3fe0d0",
    "root_burn": "#ff7a1f",
    "root_charred": "#1e1c1b",
    "has_grass": true
  },
  "wall_recipe": "recipes/wall_segment.json",
  "tombstone_recipe": "recipes/tombstone.json",
  "fence_recipe": "recipes/graveyard_fence.json",
  "props_style": "graveyard",
  "stones": {
    "warding": {
      "recipe": "recipes/warding_stone.json",
      "light_color": "#3fe0d0",
      "light_y": 2.9,
      "light_intensity": 1.4,
      "light_range": 3.5,
      "light_min_tier": 3,
      "projectile_color": "#3fe0d0",
      "projectile_shape": "bolt",
      "icon_id": "warding"
    }
  },
  "creatures": {
    "shambler": {
      "recipe": "recipes/shambler.json",
      "anim_set": "anims/shambler.json",
      "scale": 1.2,
      "special_s": 1.3,
      "death_s": 2.4,
      "look": 0.5,
      "ragdoll": true
    }
  }
}
```

- `light_color` on a stone may be `null` or omitted for unlit stones; `light_min_tier` defaults to `3` (`1..=5`).
- `projectile_shape` accepts `"bolt"`, `"orb"`, `"needle"`, or `"none"`.
- Optional subfields with sensible Map 1 defaults: `sky.disc_color`, `fog.falloff`, `fog.sun_scatter`, `grade.bloom_threshold`, `grade.lift`, `grade.gain`, `grade.vignette`.
- `BiomeTheme::map_1()` reproduces Map 1's exact existing look (`looks.rs` and `game.rs::night`).

### 4.2 Directory Loading and `MapCatalog`

- `Content::load_dir(dir)` accepts either `map.json` or `slab_01.json` (rejecting a folder containing both, and preserving `"slab": "map_1"` for `data/proving/`), plus optional `theme.json` (falling back to `BiomeTheme::map_1()` when absent).
- `MapCatalog`:
  - `MapCatalog::map_ids() -> &'static [&'static str]`
  - `MapCatalog::entries() -> &'static [MapEntry]`
  - `MapCatalog::load_builtin(id: &str) -> Option<Content>`
  - Wired with `"map_1"` in Wave 0; Wave 1B registers `"map_2"` (`data/maps/map_2/`) and `"map_3"` (`data/maps/map_3/`).
- `examples/headless.rs` accepts `--map <id>` (selecting from `MapCatalog`), in addition to `--ground proving` and `--data <dir>`, while preserving legacy bare `--map` (and explicit `--print-map`) to print the slab ASCII.

---

## 5. Map 2 (Frozen Wasteland) & Map 3 (Volcanic Rift) Specifications

### 5.1 Map 2 — Frozen Wasteland (`map_2`, 6-Face Cube)

- **Setting & Geometry:** 20 × 20 Top (`40 × 40 m`), 6-row cliffs on all four sides (`North`, `East`, `South`, `West`, `15 m` deep), full 20 × 20 `Bottom` face (`y = -15 m`) with frost fissures, jump ledges, buildable `#` underside fragments, and bottom spawns ascending all four cliffs. `"roots_burn": false`, `"has_grass": false`.
- **Elemental Spotlight:** Frost chill/freeze/shatter (`gelu`), wet + lightning chain +50–60% (`fulmen`), and wind shove (`ventus`) buying time on icy switchbacks and cliff approaches.
- **Stone Roster (6 stones + `wall_frost`):**

| Id | Display Name | Role | Attack | Highlight |
|---|---|---|---|---|
| `frost_warding` | Glacial Ward | Core bolt tower | `bolt` | Reliable single-target shatter trigger |
| `frost_pillar` | Rime Pillar | Area slow pulse | `pulse` | Holds jump ledges and bottom choke points |
| `frost_obelisk` | Aurora Spire | Anti-air needle | `bolt` (`air`) | Answers `glacial_wyvern` waves |
| `gelu` | Gelu, the rime stone | Frost chiller/freezer | `bolt` | Chills & freezes; thaw leaves target wet for `fulmen` |
| `fulmen` | Fulmen, the storm menhir | Chaining lightning | `strike` | Chains 2–4 jumps; +50–60% damage on wet thawed enemies |
| `ventus` | Ventus, the gale cairn | Non-damage physics shove | `gust` | Shoves ground/bottom columns back along their path; recharges |

- **Creature Roster (4 mobs, derived from Part 5 `specula-exemplaria`):**

| Id | Movement | Exemplaria Source | Role |
|---|---|---|---|
| `frost_stalker` | `climber`, `jump` | `quadruped` (`grey_wolf`) | Fast climber & lane-jumper from gorges and bottom |
| `rime_husk` | `climber` | `skeleton` | Tough rime-encrusted climber ascending all 4 cliffs & bottom |
| `glacial_wyvern` | `flyer` | `winged` (`wyvern`) | Crystalline ice flyer circling the rim before diving |
| `frost_titan` | `walker` (boss, wave 10) | `biped` (giant) | ~7.5 m ice-crowned titan, high mass, summons `rime_husk` |

- **Waves, Economy & Balance Targets (10 waves, 1,000-seed sweeps):**
  - 10 waves (10–13 min run), 10 tombstones, starting dust ~180–220 (tuned by Wave 1B for 6-face coverage), wave incomes scaling smoothly to wave 10 boss.
  - **Sweep targets ("keep it risky"):** `default` layout wins **85–95%** over seeds `1..=1000` with genuine mid/late-game leaks (mean tombstones left ~4–8, min >= 1 on wins); `no_air`, `full_block`, and `none` lose 100%; **0 stranded enemies**, **0 Furor stalls**, deterministic pinned replay hashes.

### 5.2 Map 3 — Volcanic Rift (`map_3`, 6-Face Cube)

- **Setting & Geometry:** 20 × 20 Top (`40 × 40 m`), 6-row cliffs on all four sides (`15 m` deep), full 20 × 20 `Bottom` caldera face (`y = -15 m`) with scorched fissures, bottom spawns, and underside build fragments. `"roots_burn": true`, `"root_burn_s": 6.0`, `"root_regrow_s": 15.0`. Fuel cells line volcanic ash-bramble lanes so fire spreads cleanly across stretches separated by stone firebreaks.
- **Elemental Spotlight:** Fire spread across ash-bramble lanes (`rogus`), wind fanning flames 1.6× (`ventus`), temporary seismic rubble with health bars (`saxum`), `Tumidus` (`3.0 m` wall-destroying sappers), and **burning Wave-5 roots vs `Sylva` fire-immunizing ward**.
- **Stone Roster (7 stones + `wall_volcanic`):**

| Id | Display Name | Role | Attack | Highlight |
|---|---|---|---|---|
| `volcanic_warding` | Basalt Ward | Core bolt tower | `bolt` | Reliable single-target fire/magma defence |
| `volcanic_brazier` | Caldera Cairn | Heavy splash lob | `lob` | High impact splash on packed fissures |
| `volcanic_obelisk` | Cinder Spire | Anti-air needle | `bolt` (`air`) | Answers `ember_wyvern` waves |
| `rogus` | Rogus, the pyre stone | Burning fire lob | `lob` | Ignites mobs, ash-bramble fuel, and un-warded roots |
| `saxum` | Saxum, the heaving stone | Seismic spikes & rubble | `heave` | Staggers, smothers fire/burning roots, raises temporary rubble (T2/T3) |
| `ventus` | Ventus, the gale cairn | Non-damage physics shove | `gust` | Shoves mobs back into flames and fans fire 1.6× downwind |
| `sylva` | Sylva, the verdant ward | Sanctuary root ward | `pulse` | Gentle slow + `"ward_roots": true` immunizing roots in range against fire! |

- **Creature Roster (5 mobs, derived from Part 5 `specula-exemplaria`):**

| Id | Movement | Exemplaria Source | Role |
|---|---|---|---|
| `cinder_hound` | `climber`, `jump` | `quadruped` | Fast volcanic lane-jumper and climber |
| `ash_crawler` | `climber` | `arthropod` | 6-legged basalt-shelled cliff/bottom climber |
| `tumidus` | `walker`, `sapper`, `explode` (`3.0 m`) | `biped` | Bloated glowing-ember sapper: destroys walls within `3.0 m`, ignites fuel & un-warded roots |
| `ember_wyvern` | `flyer` | `winged` (`dragon`) | Jagged horned volcanic flyer |
| `obsidian_colossus` | `walker` (boss, wave 10) | `biped` (giant) | ~8 m obsidian/magma golem, high mass, summons `ash_crawler` |

- **Waves, Economy & Balance Targets (10 waves, 1,000-seed sweeps):**
  - 10 waves (10–13 min run), 10 tombstones, starting dust ~200–240 (tuned by Wave 1B for 6-face + elemental synergy), `Tumidus` introduced mid-game against walled chokes, wave-5 roots + `Rogus` + `Sylva` synergy active across waves 5–10.
  - **Sweep targets ("keep it risky"):** `default` layout (pairing `Rogus` + `Sylva` + `Saxum` + `Ventus` + anti-air) wins **85–95%** over seeds `1..=1000` with real leaks; a comparison layout omitting `Sylva` experiences measurable root ignitions and higher leaks; `no_air`, `full_block`, and `none` lose 100%; **0 stranded enemies**, **0 Furor stalls**, deterministic pinned replay hashes.

---

## 6. Engine Integration Contract (Parts 4, 5, and 6)

1. **Part 4 — Effectus VFX & WCAG 2.3.1 Flash Governor:**
   - Map 1's 8 legacy `assets/effects/*.json` files remain byte-for-byte untouched; `crates/specula/src/effectus.rs` splits validation so those 8 legacy files remain pinned while Maps 2 & 3 play Effectus cues (`fire`, `explosion`, `fulgur`, `smoke`, `sparks`, frost/wind/earth/ward cues).
   - Every `Fulmen` lightning strike and `Tumidus` flash routes strictly through the active **WCAG 2.3.1 Flash Governor** (<= 3 flashes/s, area-bounded, reduced-motion safe).
2. **Part 5 — `specula-exemplaria` & `specula-studio` Budgets:**
   - Every Map 2 and Map 3 mob and biome prop derives proportions/rigs from `specula-exemplaria` plans/kinds and builds under `games/sepulcra/assets/style.json` within `style.toml` budgets (`enemy`: 300–800 tris, `boss`: <= 2,500 tris, `stone`: <= 1,500 tris at T1/T2 and <= 3,000 tris at T3, `wall`: <= 1,000 tris).
   - Every mob anim set conforms to `graphs.creature` (`params`: `act`, `speed`, `hit`, `look_at`, `look`; `states`: `idle`, `move`, `attack`, `special`, `death`) and passes `specula_anim::checks::check_set` with 0 errors.
3. **Part 6 — Dynamic `music_set`, Campaign `story.v1`, and Tool Budget:**
   - Each map names its `specula.music_set.v1` pack in `theme.json` (`map1_set.json`, `map2_frost_set.json`, `map3_volcano_set.json`), calibrated near `-24.0 LUFS` (`<= -1.0 dBTP`, 0 clipped) via `specula_audio::music_set::audit_music_set`, crossfading live across `explore` / `combat` / `boss` / `victory` / `defeat`.
   - `assets/story/campaign.story.json` (`specula.story.v1`) narrates the 3-map campaign with a meaningful warden oath choice and 2 reachable endings, passing `specula_fabula::story::check` + `solve_reachability` (0 errors, 0 unreachable endings) with skippable `specula-audio::babble` narrator captions that never touch simulation ticks or `State::hash`.
   - Map selection uses `play_new { map: "map_1" | "map_2" | "map_3", seed: ... }`, CLI `--map`, and the Title Screen picker — adding zero top-level MCP tool names so `toolscope` keeps its 1-page 16 KiB headroom.
