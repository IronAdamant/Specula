# Sepulcra: style bible (draft)

Status: **Claude's proposal, 2026-10-13**, written for the owner to approve or change. Everything here is a
rule agents build to: shape language, palette, proportions, materials and lighting. When M4 lands, the hard
numbers move into `style.toml` and are checked automatically.

## The look in one sentence

**A moonlit graveyard on a broken slab of dark stone, floating over a sea of mist; your magic glows cyan,
the dead glow sickly green, and fire is the only warm light.**

Stylised, not realistic: chunky bevelled shapes, flat-ish colour with soft light, strong silhouettes.
Think carved board-game pieces lit by moonlight. It must read at a glance from the default camera
(pillar 4) and run on an Intel iGPU and a Steam Deck (F3).

## Three colour families, never mixed

Readability rule: **you can tell whose a thing is from its colour alone.**

| Family | Meaning | Colours (sRGB) |
|---|---|---|
| **Player (rune cyan)** | Your stones, runes, bolts, wall highlights, the cursor, friendly UI | glow `#3fe0d0`, deep `#1a8f9e`, pale `#b8fff6` |
| **Enemy (grave green)** | Undead eyes and wounds, necromantic magic, wraith trails, threat arrows | glow `#9cff4f`, deep `#3e7a1f`, sickly `#c8e66a` |
| **Fire (warm)** | Brazier cairn flames and splash only; the single warm accent in the scene | core `#ffd27a`, flame `#ff7a1f`, ember `#c2410c` |

Everything else is neutral and cool, so the three families pop:

| Neutral | Use | Colours |
|---|---|---|
| Slab stone | top face, cliffs, fragments | top `#5b6470`, cliff strata `#3d434d` / `#4a515c`, fissure floor `#262a31` |
| Carved stone | the player's stones (body, before runes) | `#8c96a3`, chamfer highlights `#aab4c0` |
| Moss and roots | nature, from wave 5; fragment edges | `#4f6b3a`, `#6d8a4a`, roots `#5a4632` |
| Bone | undead bodies | `#d8cfb8`, shadowed `#9c937e` |
| Graveyard | tombstones, fence | `#a7a39a`, lichen `#7d8a6a` |
| Night | sky, mist, background | sky `#0b1020`, mist `#2a3448`, moon `#c9d6ff` |

Rules:
- **Saturation belongs to the families.** Neutrals stay below ~25% saturation.
- **Emissive only for gameplay meaning.** Runes, eyes, bolts, fire. Nothing glows just to look nice.
- Never use green on the player side or cyan on the enemy side (accessibility: the two families also
  differ in brightness and shape, not just hue, for colour-blind players).

## Shape language

| Thing | Shape | Silhouette rule |
|---|---|---|
| Player stones | Vertical, rectangular monoliths with chamfered edges | Upright and stable. Each type has a distinct top: warding stone pointed, rune pillar flat with a ring, brazier cairn a bowl, sky obelisk a tall needle |
| Tiers I–III | More carved runes, then a capstone, then a floating rune ring | You can read the tier from the default camera without the UI |
| Walls | Low dry-stone rows, slightly irregular blocks | Knee to waist high; never hides an enemy behind it |
| Undead | Organic, hunched, broken outlines | Shambler wide and low; runner thin, leaning forward; wraith a tattered inverted cone with no feet; boss a giant ribcage and spine |
| Slab | Thick, layered stone with sharp fractures | Flat top, vertical cliffs with horizontal strata, jagged underside that fades into the mist |
| Lane-jump points | Cracked ledges with a pale chalk-like scar | Visible from above at a glance |
| Graveyard | Small, dense, pale tombstones inside a low fence | The pale centre of the slab is the "eye" of the composition |

Bevel everything: no hard 90° edges on anything you build (bevel about 4–8% of the smallest dimension).
It reads better at low resolution and catches the moonlight.

## Proportions (1 lane cell = 2 m)

| Thing | Size |
|---|---|
| Slab top face | about 40 × 40 m; cliffs about 15 m high |
| Warding stone tier I | 1.0 × 1.0 × 2.4 m (tier III about 3.2 m with the rune ring) |
| Sky obelisk | 0.8 × 0.8 × 4 m |
| Wall segment | 2 m long, 0.6 m deep, 0.9 m high |
| Shambler / runner / wraith | 1.7 m / 1.8 m / 2.2 m tall |
| Boss | about 8 m tall |
| Tombstone | 0.5 × 0.15 × 0.8 m |

Gameplay pieces are slightly oversized compared with reality, so they read from 30–60 m away.

## Light and atmosphere

- **Key light: the moon.** Cool `#c9d6ff`, low angle (about 30° up), so cliffs on one side are lit and
  the other side falls into blue shadow. The lit side changes as you rotate the slab, which helps you read
  which face you're looking at.
- **Ambient:** dim blue-violet `#2a3448`, about 0.2–0.3 of the key.
- **Local lights:** brazier fire (warm, flickering), stone runes (small cyan point lights at tier III only,
  to save light budget), wraiths (faint green).
- **Mist below the slab** (height fog, M2) hides the void and makes the slab float. Enemies climb up out
  of the mist, which is also the telegraph for a cliff attack.
- **Tone mapping:** ACES with exposure around 1.1; slight bloom on emissives only (M2 post).
- **Shadows:** one directional shadow map for the moon; the blob shadows already in the engine work for
  units if the budget is tight on the iGPU.

## Materials (presets)

All use the engine's `standard` material. Textures are optional; the base look must work with vertex
colour and roughness alone (procedural tier 1).

| Preset | Colour | Roughness | Metallic | Emissive | Notes |
|---|---|---|---|---|---|
| `slab_stone` | `#5b6470` | 0.9 | 0 | 0 | strata as vertex-colour bands |
| `carved_stone` | `#8c96a3` | 0.75 | 0 | 0 | |
| `rune_glow` | `#3fe0d0` | 0.4 | 0 | 2.5 | inset runes, bolts |
| `bone` | `#d8cfb8` | 0.7 | 0 | 0 | |
| `grave_glow` | `#9cff4f` | 0.5 | 0 | 2.0 | eyes, trails |
| `iron` | `#5c6168` | 0.45 | 0.9 | 0 | brazier bowl, fence |
| `fire` | `#ff7a1f` | 1.0 | 0 | 3.0 | additive particles later |
| `wraith` | `#9cff4f` | — | — | 0.8 | `glass`, opacity 0.35 |
| `moss` | `#4f6b3a` | 0.95 | 0 | 0 | |

## UI (M5, but the rules start now)

- Carved-stone panels (neutral `#2b3038`, bevelled edges), ivory text `#ece6d6`, player cyan for
  highlights and selection, grave green only for threats.
- Glowing highlights (cursor, selection, range dots) use the saturated glow `#3fe0d0`, never pale `#b8fff6`: a pale
  colour with a glow tone-maps to near-white (`looks::highlight` in `games/sepulcra-app`).
- A clean sans-serif text face for legibility on the Deck at 800p (minimum 9 px cap height at 800p).
  Decorative serif only for titles.
- Threat arrows at the screen edge use grave green and pulse; they point to the face under attack.

## Performance budget (F3)

| Item | Budget |
|---|---|
| Frame | 60 fps at 1080p on the Intel iGPU (16.6 ms), 60 fps at 800p on the Deck |
| Triangles per enemy | 300–800 (instanced; hundreds on screen) |
| Triangles per stone | about 1.5k (tier III up to 3k) |
| Point lights on screen | 16 maximum (engine limit); prefer emissive without lights |
| Draw calls | under 300 per frame after instancing |

## Map 2: Frozen Wasteland (6-face cube)

**A wind-scoured glacial cube adrift in polar twilight; frost-faceted wards glow rune-cyan, undead ice-walkers burn grave-green, and lightning snaps crisp white-cyan over rimed stone.**

### Colour families and neutrals (Map 2)

The three gameplay families stay intact (`#3fe0d0` player cyan, `#9cff4f` enemy grave green, `#ff7a1f` fire warm — unused by Map 2's frost roster so no enemy or environment surface ever imitates fire). Neutrals shift to colder polar slate and deep glacier blue while staying low-saturation and darker than the glowing families so cyan and green remain legible at 40 m:

| Role | Use | Colours (sRGB) |
|---|---|---|
| Glacial slab top | top-face fragments, bottom underside fragments | top `#6d7d8f`, bottom `#5b6d80`, chalk `#e4edf5`, frost roots `#6e8499` |
| Frozen cliff strata | 4 vertical ice-sheathed cliffs | strata `#3e4c5e` / `#4e6075`, fissure floor `#1f2836` |
| Graveyard | frost-rimmed sanctuary centre | stone `#b8c4d0`, ice-rim `#90a8c0` |
| Polar sky & mist | arctic dusk zenith, icy horizon, deep void | sky `#081324`, horizon `#253c56`, void `#040812` |
| Key & ambient light | pale polar moon/sun (`35°` up), crisp blue-grey ambient | key `#dceaff` (0.70), ambient `#38506e` (1.55) |
| Glacier accents | faceted ice cores on Frost stones & spires (non-emissive or low-emissive crystal) | `#9ad6e8`, deep glacier `#2d647c` |
| Cross-edge paths | glowing rim guide chevrons (`Top↔Cliff`, `Cliff↔Bottom`) | rune cyan `#3fe0d0` (emissive 1.2) |

### Shape language and roster (Map 2)

- **Six frost stones + `wall_frost` (all chamfered crystal-and-slate monoliths, tier I–III progression visible via rune count, ice crowns, and floating T3 rings):**
  - `frost_warding` (Glacial Ward): faceted ice-crystal obelisk.
  - `frost_pillar` (Rime Pillar): frosted hexagonal monolith with an ice crown.
  - `frost_obelisk` (Aurora Spire): tall crystalline anti-air needle.
  - `gelu` (Gelu, Rime Stone): glacial prism chiller/freezer with angular frost ribs.
  - `fulmen` (Fulmen, Storm Menhir): twin-horned lightning conductor (flashes strictly gated by the WCAG 2.3.1 Flash Governor).
  - `ventus` (Ventus, Gale Cairn): sculpted wind-vane stone spiral.
  - `wall_frost`: hewn glacial ice-block barrier (`<= 1,000` tris), knee-to-waist high.
- **Four frost mobs (derived from `specula-exemplaria`, `300–800` tris; boss `<= 2,500` tris):**
  - `frost_stalker` (quadruped wolf-derived): low, ice-maned climber and lane-jumper.
  - `rime_husk` (skeleton-derived): broad rime-encrusted climber with grave-green eye sockets.
  - `glacial_wyvern` (winged wyvern-derived): angular ice-winged flyer gliding above the rim.
  - `frost_titan` (biped giant-derived Wave-10 boss): ~7.5 m ice-crowned colossus summoning `rime_husk`.
- **Props (`has_grass: false`):** frost-dusted spruce pines (`frost_pine`), glacial ice spires (`glacial_spire`), frost crystal clusters (`frost_crystal`).

---

## Map 3: Volcanic Rift (6-face cube)

**A cracked basalt caldera floating over ash and dull crimson mist; obsidian-and-basalt wards carve dark silhouettes, `Rogus` and `Tumidus` blaze warm fire-orange, and `Sylva`'s cyan-veined emerald roots shine unmistakable inside the firestorm.**

### Colour families and neutrals (Map 3)

Volcanic stone stays dark, desaturated charcoal-basalt (`< 18%` saturation) so warm fire (`#ff7a1f` / `#ffd27a`) belongs strictly to active gameplay heat (`Rogus`, burning grass/roots, `Tumidus` core, magma vents kept muted below fire emissive) while player rune cyan (`#3fe0d0`) and enemy grave green (`#9cff4f`) cut cleanly through the ash haze:

| Role | Use | Colours (sRGB) |
|---|---|---|
| Basalt slab | top-face fragments, bottom underside fragments | top `#524946`, bottom `#5e4b45`, chalk `#b8a99a` |
| Caldera cliffs | 4 dark hexagonal-basalt cliff faces | strata `#2d2827` / `#383230`, fissure floor `#1b1818` |
| Graveyard | ash-dusted sanctuary slabs | stone `#7a7470`, rim `#5e5854` |
| Volcanic sky & mist | smoke-dark zenith, warm ash horizon, soot void | sky `#160d0c`, horizon `#3d2620`, void `#0a0606` |
| Key & ambient light | smoky amber-pale rift light (`28°` up), warm copper fill (`#ff9a62`, `0.62`) | key `#e8cdb8` (0.65), fill `#ff9a62` (0.62), ambient `#3b3033` (1.45) |
| Wave-5 roots (4 states) | normal, `Sylva`-immunized, burning, charred soot | normal `#5a4632`; **immune veins `#3fe0d0` over emerald bark `#2a8f7a`**; burning `#ff7a1f`; charred `#1e1c1b` |

### Immunized-root readability rule (Closed Decision B)

When `roots_burn` is enabled, a player must tell all four root states apart at 40 m and under every colorblind filter in `vision.json`:

1. **Normal root (`#5a4632`):** matte earthy brown bark, non-emissive.
2. **`Sylva`-immunized root (`#3fe0d0` rune veins over `#2a8f7a` living emerald bark):** player-cyan emissive veins (`emissive 1.6`) tracing along the root strands — reads immediately as player magic by both hue and luminance.
3. **Burning root (`#ff7a1f` flame + embers):** bright warm flame-orange emissive + animated embers/smoke; signals lost slow and ground-ignition hazard.
4. **Charred soot (`#1e1c1b`):** flat near-black burnt stubble until regrowth completes (`15 s`).

### Shape language and roster (Map 3)

- **Seven volcanic stones + `wall_volcanic` (angular hexagonal basalt columns & iron-bound rims, tier I–III progression):**
  - `volcanic_warding` (Basalt Ward): jagged obsidian-column bolt spire.
  - `volcanic_brazier` (Caldera Cairn): molten basalt splash bowl.
  - `volcanic_obelisk` (Cinder Spire): forked volcanic anti-air spire.
  - `rogus` (Rogus, Pyre Stone): slotted iron-and-basalt flame kiln.
  - `saxum` (Saxum, Heaving Stone): tiered seismic basalt plinth raising temporary rubble with screen-space health bars.
  - `ventus` (Ventus, Gale Cairn): sculpted wind-vane stone spiral fanning flames 1.6× downwind.
  - `sylva` (Sylva, Verdant Ward): living-stone sanctuary monolith wreathed in cyan-veined emerald roots and a glowing rune halo.
  - `wall_volcanic`: jagged basalt-and-slag barricade (`<= 1,000` tris).
- **Five volcanic mobs (derived from `specula-exemplaria`, `300–800` tris; boss `<= 2,500` tris):**
  - `cinder_hound` (quadruped-derived): lean scorched ember lane-jumper and climber.
  - `ash_crawler` (arthropod-derived): 6-legged basalt-shelled cliff and underside climber.
  - `tumidus` (biped-derived sapper): unmistakably bloated silhouette with glowing magma belly cracks (`3.0 m` blast radius).
  - `ember_wyvern` (winged dragon-derived): jagged horned volcanic flyer.
  - `obsidian_colossus` (biped giant-derived Wave-10 boss): ~8 m magma-seamed obsidian titan summoning `ash_crawler`.
- **Props:** scorched dead snags (`volcanic_snag`), basalt arches (`basalt_arch`), muted magma vents (`magma_vent`).

---

## Decided (owner, 2026-10-22 & 2026-12-13)

- **Night:** readable moonlight. Fire and runes carry the mood, and enemies must always be visible.
- **The setting:** the floating slab over mist, made stylish.
- **Colour roles:** cyan for magic, green for the dead. Fire colour is for fire only: "can't afford" is shown dim or
  desaturated, never fire-coloured (the asset studio enforces this).
- **Moss:** may exceed the saturation rule on map 1, and real grass blades should replace flat green patches.
- **The fence:** iron.
- **Fonts:** open licence (SIL OFL).
- **Maps for v1.0:** map 1 is the dark graveyard (preserved untouched); map 2 is a 6-face frozen wasteland with unique mobs and frost versions
  of the towers; map 3 is a 6-face volcanic rift with `Tumidus` (`3.0 m` blast, Decision A), burning Wave-5 roots, and `Sylva` fire-immunizing cyan-veined roots (Decision B). Full multi-map schema: [docs/design/SEPULCRA_MAPS.md](../../docs/design/SEPULCRA_MAPS.md).

Anything still undecided is in [HANDOFF.md](../../HANDOFF.md#open-owner-decisions).
