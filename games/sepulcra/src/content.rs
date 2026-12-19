//! Content as data: the map, stones, enemies and waves are JSON files under `data/`, so agents
//! tune the game without touching code. Everything is validated on load and converted to the
//! sim's fixed-point units ([`crate::fixed`]) once.
//!
//! The default game is embedded with `include_str!`; [`Content::load_dir`] reads a custom set
//! (same four file names) for balance experiments.

use std::path::Path;

use specula_core::hash::StableHasher;
use specula_core::Json;

use crate::error::{DataError, ErrorCode, Obj};
use crate::fixed::{milli, mm, permille, ticks, TICK_HZ};
use crate::map::{CellId, Map};
use crate::theme::BiomeTheme;

pub const SLAB_01_JSON: &str = include_str!("../data/slab_01.json");
pub const STONES_JSON: &str = include_str!("../data/stones.json");
pub const ENEMIES_JSON: &str = include_str!("../data/enemies.json");
pub const WAVES_JSON: &str = include_str!("../data/waves.json");
/// The proving ground's content (map 1's slab; `data/proving/`).
pub const PROVING_STONES_JSON: &str = include_str!("../data/proving/stones.json");
pub const PROVING_ENEMIES_JSON: &str = include_str!("../data/proving/enemies.json");
pub const PROVING_WAVES_JSON: &str = include_str!("../data/proving/waves.json");
/// Built-in Map 2 (Frozen Wasteland) data bundle (`data/maps/map_2/`).
pub const MAP_2_MAP_JSON: &str = include_str!("../data/maps/map_2/map.json");
pub const MAP_2_STONES_JSON: &str = include_str!("../data/maps/map_2/stones.json");
pub const MAP_2_ENEMIES_JSON: &str = include_str!("../data/maps/map_2/enemies.json");
pub const MAP_2_WAVES_JSON: &str = include_str!("../data/maps/map_2/waves.json");
pub const MAP_2_THEME_JSON: &str = include_str!("../data/maps/map_2/theme.json");
/// Built-in Map 3 (Volcanic Rift) data bundle (`data/maps/map_3/`).
pub const MAP_3_MAP_JSON: &str = include_str!("../data/maps/map_3/map.json");
pub const MAP_3_STONES_JSON: &str = include_str!("../data/maps/map_3/stones.json");
pub const MAP_3_ENEMIES_JSON: &str = include_str!("../data/maps/map_3/enemies.json");
pub const MAP_3_WAVES_JSON: &str = include_str!("../data/maps/map_3/waves.json");
pub const MAP_3_THEME_JSON: &str = include_str!("../data/maps/map_3/theme.json");
/// Built-in Map 4 (The Sunken Ossuary) data bundle (`data/maps/map_4/`).
pub const MAP_4_MAP_JSON: &str = include_str!("../data/maps/map_4/map.json");
pub const MAP_4_STONES_JSON: &str = include_str!("../data/maps/map_4/stones.json");
pub const MAP_4_ENEMIES_JSON: &str = include_str!("../data/maps/map_4/enemies.json");
pub const MAP_4_WAVES_JSON: &str = include_str!("../data/maps/map_4/waves.json");
pub const MAP_4_THEME_JSON: &str = include_str!("../data/maps/map_4/theme.json");

const MAP_1_LAYOUTS: [(&str, &str); 4] = [
    ("centre", include_str!("../data/layouts/centre.json")),
    ("no_air", include_str!("../data/layouts/no_air.json")),
    ("full_block", include_str!("../data/layouts/full_block.json")),
    ("none", include_str!("../data/layouts/none.json")),
];

const MAP_2_LAYOUTS: [(&str, &str); 4] = [
    ("default", include_str!("../data/maps/map_2/layouts/default.json")),
    ("no_air", include_str!("../data/maps/map_2/layouts/no_air.json")),
    ("full_block", include_str!("../data/maps/map_2/layouts/full_block.json")),
    ("none", include_str!("../data/maps/map_2/layouts/none.json")),
];

const MAP_3_LAYOUTS: [(&str, &str); 5] = [
    ("default", include_str!("../data/maps/map_3/layouts/default.json")),
    ("no_air", include_str!("../data/maps/map_3/layouts/no_air.json")),
    ("full_block", include_str!("../data/maps/map_3/layouts/full_block.json")),
    ("none", include_str!("../data/maps/map_3/layouts/none.json")),
    ("no_sylva", include_str!("../data/maps/map_3/layouts/no_sylva.json")),
];

const MAP_4_LAYOUTS: [(&str, &str); 4] = [
    ("default", include_str!("../data/maps/map_4/layouts/default.json")),
    ("no_air", include_str!("../data/maps/map_4/layouts/no_air.json")),
    ("full_block", include_str!("../data/maps/map_4/layouts/full_block.json")),
    ("none", include_str!("../data/maps/map_4/layouts/none.json")),
];

/// Index into [`Content::stones`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StoneKind(pub u8);

/// Index into [`Content::enemies`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EnemyKind(pub u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Targets {
    Ground,
    Air,
    Both,
}

impl Targets {
    pub fn hits(self, flies: bool) -> bool {
        match self {
            Targets::Ground => !flies,
            Targets::Air => flies,
            Targets::Both => true,
        }
    }
}

/// Which enemy in range a stone shoots. Ties go to the lowest enemy id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// Least distance left to the graveyard (the classic default).
    First,
    /// Most distance left.
    Last,
    /// Most hit points left (ties: first).
    Strongest,
    /// Nearest to the stone.
    Closest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attack {
    /// A homing projectile: it follows its target and always hits unless the target dies first.
    Bolt,
    /// An unguided projectile thrown at where the target stood; it splashes on landing, so fast
    /// enemies can step out of it.
    Lob,
    /// An instant pulse on every eligible enemy in range (no projectile).
    Pulse,
    /// Lightning (elemental stones): an instant strike on the target that chains to the nearest
    /// others (`chain`, `chain_m`), stronger on the wet, ended by the grounded.
    Strike,
    /// Wind (elemental stones): deals nothing; every eligible enemy in range is shoved back
    /// along its path (`push_m` over `push_s`), and the stone must recharge (`cooldown_s`).
    Gust,
    /// Earth (elemental stones): stone spikes erupt along the target's lane (`line` cells):
    /// damage and a stagger, fire smothered; at higher tiers a rubble barrier that crumbles.
    Heave,
}

impl Attack {
    /// The elemental attacks (proving ground only, until the owner says otherwise).
    pub fn is_elemental(self) -> bool {
        matches!(self, Attack::Strike | Attack::Gust | Attack::Heave)
    }
}

/// A tier's elemental numbers (all zero on the shipped stones, so the content hash and every
/// run of the shipped maps are as they were).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TierEl {
    /// Fire: milli-HP per tick while burning, and for how long.
    pub burn: i32,
    pub burn_ticks: u32,
    /// Lightning: further enemies the strike jumps to, how far (mm), permille of the damage
    /// each jump keeps, and the extra damage on the wet (permille).
    pub chain: u8,
    pub chain_range: i32,
    pub chain_keep: i32,
    pub wet_bonus: i32,
    /// Frost: chill added per hit (permille; 1000 freezes at once, divided by the enemy's mass),
    /// how long a freeze lasts, and the extra damage of the hit that shatters it (permille).
    pub chill: i32,
    pub freeze_ticks: u32,
    pub shatter: i32,
    /// Wind: how far a gust shoves an enemy of mass 1 back along its path (mm), and over how
    /// many ticks.
    pub push: i32,
    pub push_ticks: u32,
    /// Earth: lane cells the spikes erupt along, how long they stagger, and the rubble barrier
    /// they leave (milli-HP, ticks; 0 = none).
    pub line: u8,
    pub stagger_ticks: u32,
    pub rubble_hp: i32,
    pub rubble_ticks: u32,
    /// Sanctuary ward (Sylva / Reliquary Beacon): immunizes rooted cells within this tier's range
    /// (and `edge_reach_m` across shared rims) against fire ignition, extinguishing burning roots
    /// immediately on placement or upgrade.
    pub ward_roots: bool,
    /// Direct wetness applied on hit (ticks; `0` unless set, e.g. Map 4 `siphon_monolith`).
    pub wet_ticks: u32,
    /// Damage aura bonus (permille, `0..=1000`) granted to adjacent stones within range
    /// (e.g. Map 4 `reliquary_beacon`; `0` on Maps 1–3).
    pub aura_boost: i32,
}

impl TierEl {
    pub fn is_zero(&self) -> bool {
        *self == TierEl::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tier {
    /// Dust to carve this tier (tier I: the stone; II and III: the upgrade).
    pub cost: i32,
    pub range: i32,
    pub cooldown: u32,
    /// Milli-HP per hit.
    pub damage: i32,
    /// Projectile speed in mm per tick.
    pub projectile_speed: i32,
    pub splash: i32,
    /// Speed reduction in permille.
    pub slow: i32,
    pub slow_ticks: u32,
    /// The elemental numbers (zero unless the stone is elemental).
    pub el: TierEl,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoneDef {
    pub id: String,
    pub name: String,
    pub glyph: char,
    pub targets: Targets,
    pub policy: Policy,
    pub attack: Attack,
    pub tiers: Vec<Tier>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summon {
    pub enemy: EnemyKind,
    pub every: u32,
    pub count: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Movement {
    /// Walks the top face; can't climb cliffs.
    Walker,
    /// Walks and climbs cliff lanes.
    Climber,
    /// Flies the ring round the rim, then dives at the graveyard; ignores walls.
    Flyer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnemyDef {
    pub id: String,
    pub name: String,
    pub glyph: char,
    /// Milli-HP.
    pub hp: i32,
    /// mm per second.
    pub speed: i32,
    pub movement: Movement,
    /// Speed on cliff lanes, permille of `speed`.
    pub climb_speed: i32,
    /// Can leap cracked ledges (the `jump` object is present). A leaper always treats a ledge
    /// as an open route, whatever its chance.
    pub leaps: bool,
    /// Chance, permille, to take a ledge as a shortcut while a walking route exists.
    pub jump_chance: i32,
    /// A jump is only taken when it lands no more than this much farther from the graveyard.
    pub jump_detour: i32,
    /// Ring hops a flyer circles before diving: uniform in `min..=max`.
    pub circle: (u16, u16),
    /// Grave-dust per kill: uniform in `min..=max` (the `drops` stream).
    pub dust: (i32, i32),
    pub tombstones: i32,
    /// Milli-HP of wall damage per tick.
    pub wall_damage: i32,
    pub summon: Option<Summon>,
    /// How heavy it is to the elements, permille (1000 unless given): a gust's shove and a
    /// frost's chill are divided by it.
    pub mass: i32,
    /// Seeks the player's walls: it follows the breach field even while an open route exists,
    /// so a wall on its cheapest way through is where it goes (the exploding dead).
    pub sapper: bool,
    /// It bursts: on reaching a wall it is breaking, when killed (unless frozen), when struck
    /// by lightning, and when its fuse burns down after it catches fire.
    pub burst: Option<Burst>,
    /// Periodic elemental shield buffer (`None` on Maps 1–3; used by Map 4 `ossuary_archon`).
    pub shield: Option<Shield>,
}

/// A boss's periodic elemental barrier: absorbs incoming damage before HP, taking +50% bonus from
/// wet/frozen-shatter hits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shield {
    /// Base milli-HP (scaled by the wave's `hp_scale`).
    pub hp: i32,
    /// Ticks between shield recharges.
    pub every: u32,
}

/// An exploding enemy's blast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Burst {
    /// Every wall (and rubble) whose cell centre is within this of the blast is destroyed, and
    /// every ground enemy within it is hurt and shoved.
    pub radius: i32,
    /// Milli-HP to every ground enemy in the radius.
    pub damage: i32,
    /// mm each enemy in the radius is shoved back along its path (mass 1).
    pub push: i32,
    /// Ticks from catching fire to bursting.
    pub fuse: u32,
}

impl EnemyDef {
    pub fn flies(&self) -> bool {
        self.movement == Movement::Flyer
    }

    pub fn climbs(&self) -> bool {
        self.movement == Movement::Climber
    }
}

/// Where one enemy of a group appears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnPoint {
    /// Index into [`Map::spawns`].
    Ground(u16),
    /// Index into the air ring's entries.
    Air(u16),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub enemy: EnemyKind,
    pub count: u16,
    /// Each enemy picks one of these (the `waves` stream).
    pub from: Vec<SpawnPoint>,
    /// Ticks after the wave starts.
    pub start: u32,
    pub every: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaveDef {
    /// Ticks until the next wave starts on its own.
    pub duration: u32,
    /// Dust granted when the wave starts.
    pub income: i32,
    /// Enemy HP scale, permille.
    pub hp_scale: i32,
    pub groups: Vec<Group>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WallDef {
    pub cost: i32,
    /// Milli-HP.
    pub hp: i32,
    /// Extra route cost per wall when enemies pick which wall to break.
    pub breach_penalty: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Nature {
    /// Roots appear when this wave starts.
    pub from_wave: u16,
    /// Stones at this tier index or above grow roots (1 = tier II).
    pub min_tier: u8,
    pub radius: i32,
    /// Permille slow on rooted lane cells.
    pub slow: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    pub start_dust: i32,
    pub tombstones: i32,
    pub build_ticks: u32,
    /// Milli-dust per second left on the wave timer when the next wave is called early.
    pub early_call_milli_per_s: i32,
    /// A stone reaches another face only within this distance of their shared rim.
    pub edge_reach: i32,
    pub refund_percent: i32,
    pub wall: WallDef,
    pub nature: Nature,
    /// The elements' own numbers (`stones.json` `elements`; off on the shipped maps).
    pub elements: Elements,
}

/// The elements' rules (`stones.json` `elements`): how fire moves between enemies and over the
/// slab's fuel, how long the wet stay wet, how a gust leans a fire. `on` is false (and every
/// number 0) when the key is absent, which is the shipped maps' case.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Elements {
    pub on: bool,
    /// Ticks between spread steps (fire's heat moves only on these).
    pub spread_ticks: u32,
    /// A burning enemy sets alight any other within this (mm) at a spread step.
    pub mob_reach: i32,
    /// Heat crosses from a burning fuel cell to fuel cells whose centres are within this (mm).
    pub cell_reach: i32,
    /// Heat (permille of what ignites) a burning cell gives a neighbour per spread step, before
    /// the wind's lean.
    pub cell_heat: i32,
    /// Ticks a fuel cell burns before it is spent (burnt: char that burns no more).
    pub cell_burn_ticks: u32,
    /// The burn a ground enemy catches from a fire (a burning cell within `cell_reach` of it, or
    /// a burning enemy within `mob_reach`): milli-HP per tick, for `catch_ticks`.
    pub cell_burn: i32,
    pub catch_ticks: u32,
    /// Ticks an enemy stays wet after it thaws, and a cell after frost or earth covers it.
    pub wet_ticks: u32,
    /// How a gust leans a fire: heat downwind × (1 + lean), upwind × (1 − lean), permille.
    pub lean: i32,
    /// Ticks a gust's wind lingers over its area.
    pub gust_ticks: u32,
    /// Chill an enemy loses per tick (permille).
    pub chill_fade: i32,
    /// The dead lean into the wind: each shove an enemy takes, from any cairn or blast, is this
    /// much (permille) weaker than the one before it ([`shove_mm`]): the dead lean into it, so
    /// what the wind takes from one enemy is a geometric series that ends (the first sweep found
    /// a stall without it). What ends any hold for good is furor (DESIGN.md, "Furor").
    pub shove_fade: i32,
    /// Wave-5 nature roots can catch fire from fire splashes, burning enemies, or `Tumidus`
    /// blasts (closed Owner Decision B, 2026-12-13; false on Map 1 and proving ground).
    pub roots_burn: bool,
    /// Ticks a burning root burns before charring (default 6 s = 180 ticks).
    pub root_burn_ticks: u32,
    /// Ticks a charred root takes to regrow (default 15 s = 450 ticks).
    pub root_regrow_ticks: u32,
}

/// How far the shove an enemy takes after `n` others moves it (mm): `push` (mm, on mass 1)
/// divided by the enemy's `mass` (permille), times `keep` permille once for each shove before
/// it, rounded down at every step (`keep` is 1000 less [`Elements::shove_fade`]). Once the share
/// reaches 0 it stays 0: no shove moves that enemy again (a gust at it then keeps its charge).
pub fn shove_mm(push: i32, mass: i32, keep: i32, n: u16) -> i32 {
    let mut share = SHOVE_WHOLE;
    for _ in 0..n {
        share = share * i64::from(keep) / 1000;
        if share == 0 {
            return 0;
        }
    }
    shove_of(push, mass, share)
}

/// A whole shove's share, in millionths.
const SHOVE_WHOLE: i64 = 1_000_000;

fn shove_of(push: i32, mass: i32, share: i64) -> i32 {
    (i64::from(push) * 1000 / i64::from(mass.max(1)) * share / SHOVE_WHOLE).min(i64::from(i32::MAX)) as i32
}

/// **A wave's hour** (DESIGN.md, "Furor"): this many ticks after the wave's last entry, any of its
/// dead still standing are in furor, and nothing holds them. Twenty minutes, the room a run has
/// always had after its last wave begins: the stock proving runs and the shipped runs end far
/// inside it (over three seeds of every proving and shipped layout, the longest any wave's dead
/// stood past its last entry was 4,170 ticks, 2.3 minutes), so no stock result moves, and a wave that lasts twenty minutes past its last entry is a hold, not play.
pub const WAVE_HOUR_TICKS: u32 = 20 * 60 * TICK_HZ;

/// A run's length as the rules state it ([`Content::run_bound`]), in ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunBound {
    /// The latest hour of any wave on its schedule: from it every enemy standing is in furor.
    pub hour: u64,
    /// The longest any kind then takes to walk (or fly) the rest of its way, unhindered.
    pub walk: u64,
    /// What a leaper's chance leaps can add to that, with no shoves.
    pub leaps: u64,
    /// `hour + walk + leaps + 1`: no run lasts longer.
    pub ticks: u64,
}

impl WaveDef {
    /// Ticks after the wave begins that its last enemy enters.
    pub fn entry_span(&self) -> u32 {
        self.groups.iter().map(|g| g.start.saturating_add(u32::from(g.count.saturating_sub(1)).saturating_mul(g.every))).max().unwrap_or(0)
    }
}

#[derive(Clone, Debug)]
pub struct Content {
    pub map: Map,
    pub stones: Vec<StoneDef>,
    pub enemies: Vec<EnemyDef>,
    pub waves: Vec<WaveDef>,
    pub rules: Rules,
    /// The cells that burn (`elements.fuel`), in cell order; empty without elements.
    pub fuel: Vec<CellId>,
    /// Whether anything uses the elements (see [`Content::elemental`]), worked out once.
    pub uses_elements: bool,
    /// Stable hash of the parsed content (see [`content_hash`]): part of every state hash, so a
    /// replay can tell when it is run against different content.
    pub hash: u64,
    /// Data-driven visual, audio and story theme (`theme.json`; presentation-only, not hashed).
    pub theme: BiomeTheme,
}

/// Metadata for a registered built-in map in [`MapCatalog`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub subtitle: &'static str,
}

/// Registry of built-in Sepulcra maps (`map_1`, `map_2`, `map_3`, and `map_4`).
pub struct MapCatalog;

impl MapCatalog {
    pub const ENTRIES: &'static [MapEntry] = &[
        MapEntry { id: MAP_1, name: "The Graveyard", subtitle: "I · The Graveyard" },
        MapEntry { id: MAP_2, name: "Frozen Wasteland", subtitle: "II · Frozen Wasteland" },
        MapEntry { id: MAP_3, name: "Volcanic Rift", subtitle: "III · Volcanic Rift" },
        MapEntry { id: MAP_4, name: "The Sunken Ossuary", subtitle: "IV · The Sunken Ossuary" },
    ];

    pub fn map_ids() -> &'static [&'static str] {
        &[MAP_1, MAP_2, MAP_3, MAP_4]
    }

    pub fn entries() -> &'static [MapEntry] {
        Self::ENTRIES
    }

    pub fn load_builtin(id: &str) -> Option<Content> {
        match id {
            MAP_1 => Some(Content::builtin()),
            MAP_2 => Some(
                Content::from_texts_with_theme(MAP_2_MAP_JSON, MAP_2_STONES_JSON, MAP_2_ENEMIES_JSON, MAP_2_WAVES_JSON, "map.json", Some(MAP_2_THEME_JSON))
                    .expect("built-in map_2 content is valid"),
            ),
            MAP_3 => Some(
                Content::from_texts_with_theme(MAP_3_MAP_JSON, MAP_3_STONES_JSON, MAP_3_ENEMIES_JSON, MAP_3_WAVES_JSON, "map.json", Some(MAP_3_THEME_JSON))
                    .expect("built-in map_3 content is valid"),
            ),
            MAP_4 => Some(
                Content::from_texts_with_theme(MAP_4_MAP_JSON, MAP_4_STONES_JSON, MAP_4_ENEMIES_JSON, MAP_4_WAVES_JSON, "map.json", Some(MAP_4_THEME_JSON))
                    .expect("built-in map_4 content is valid"),
            ),
            _ => None,
        }
    }

    /// Built-in scripted layouts for a registered map (`(name, json)` pairs).
    pub fn builtin_layouts(id: &str) -> Option<&'static [(&'static str, &'static str)]> {
        match id {
            MAP_1 => Some(&MAP_1_LAYOUTS),
            MAP_2 => Some(&MAP_2_LAYOUTS),
            MAP_3 => Some(&MAP_3_LAYOUTS),
            MAP_4 => Some(&MAP_4_LAYOUTS),
            _ => None,
        }
    }

    /// Default layout name for a registered built-in map (`"centre"` on `map_1`, `"default"` on `map_2`/`map_3`/`map_4`).
    pub fn default_layout(id: &str) -> Option<&'static str> {
        match id {
            MAP_1 => Some("centre"),
            MAP_2 | MAP_3 | MAP_4 => Some("default"),
            _ => None,
        }
    }
}

impl Content {
    /// The default game (embedded data). Panics only if the shipped data is invalid, which the
    /// test suite rules out.
    pub fn builtin() -> Content {
        Content::from_texts(SLAB_01_JSON, STONES_JSON, ENEMIES_JSON, WAVES_JSON).expect("built-in content is valid")
    }

    pub fn from_texts(map: &str, stones: &str, enemies: &str, waves: &str) -> Result<Content, DataError> {
        Content::from_texts_with_theme(map, stones, enemies, waves, "slab_01.json", None)
    }

    /// Parses content texts plus an optional `theme.json` (defaults to [`BiomeTheme::map_1`]).
    pub fn from_texts_with_theme(map: &str, stones: &str, enemies: &str, waves: &str, map_file: &str, theme_json: Option<&str>) -> Result<Content, DataError> {
        let map_v = Map::parse(map, map_file)?;
        let (stone_defs, mut rules, fuel) = parse_stones(stones, &map_v)?;
        let enemy_defs = parse_enemies(enemies)?;
        check_summons(&map_v, &enemy_defs)?;
        let wave_defs = parse_waves(waves, &map_v, &enemy_defs, &mut rules)?;
        let theme = match theme_json {
            Some(t) => BiomeTheme::parse(t, "theme.json")?,
            None => BiomeTheme::map_1(),
        };
        let mut c = Content { map: map_v, stones: stone_defs, enemies: enemy_defs, waves: wave_defs, rules, fuel, uses_elements: false, hash: 0, theme };
        c.uses_elements = c.compute_elemental();
        check_elements(&c)?;
        c.hash = content_hash(&c);
        Ok(c)
    }

    /// The proving ground (DESIGN.md, "Elemental stones"): map 1's slab with the four shipped
    /// stones, the five elemental ones and the exploding dead, and waves chosen to exercise each
    /// element and each combination. The shipped game ([`Content::builtin`]) is untouched by it.
    pub fn proving() -> Content {
        Content::from_texts(SLAB_01_JSON, PROVING_STONES_JSON, PROVING_ENEMIES_JSON, PROVING_WAVES_JSON).expect("the proving ground's content is valid")
    }

    /// Does anything in this content use the elements? (False for the shipped maps: then the
    /// state's hash and saves are exactly as they were before the elements.)
    pub fn elemental(&self) -> bool {
        self.uses_elements
    }

    fn compute_elemental(&self) -> bool {
        self.rules.elements.on
            || self.stones.iter().any(|s| s.attack.is_elemental() || s.tiers.iter().any(|t| !t.el.is_zero()))
            || self.enemies.iter().any(|e| e.mass != 1000 || e.sapper || e.burst.is_some() || e.shield.is_some())
    }

    /// True when any enemy defines an elemental shield phase (false on Maps 1–3 & proving ground).
    pub fn has_shields(&self) -> bool {
        self.enemies.iter().any(|e| e.shield.is_some())
    }

    /// True when any stone tier grants a damage aura boost (false on Maps 1–3 & proving ground).
    pub fn has_aura(&self) -> bool {
        self.stones.iter().any(|s| s.tiers.iter().any(|t| t.el.aura_boost > 0))
    }

    /// **A run's length, as a sum the rules state** (DESIGN.md, "Furor"): no run of this content
    /// lasts longer than [`RunBound::ticks`], whatever its stones (the walls a player builds are
    /// the one thing outside it), and [`crate::script::run`] stops at that figure.
    ///
    /// Every wave begins at the latest on its schedule (a wave called early only begins sooner),
    /// so by the latest hour of any wave on the schedule every enemy still standing is in furor
    /// (no enemy of a wave is born after its hour: entries end before it, and an enemy in furor
    /// calls no summons). From then nothing holds it: no freeze, chill, stagger, shove, slow or
    /// roots, and no rubble stands. It walks what is left of its way, at most the farthest lane
    /// cell from the graveyard on the open slab plus one edge (it may stand between two cells, or
    /// on a leap), at its own slowest pace (a climber's whole way at its climb speed); a flyer
    /// flies at most its most ring hops and its dive. A leaper may still leap by chance: once at
    /// each jump point it passes (with no shove nothing sends it back over one), each leap adding
    /// at most its ledge and its `jump_detour` to its way. So
    ///
    /// `ticks = hour + walk + leaps + 1`
    ///
    /// (one tick for the step that ends it), each term the rules' own rounding, up.
    pub fn run_bound(&self) -> RunBound {
        let mut start = u64::from(self.rules.build_ticks);
        let mut hour = 0u64;
        for w in &self.waves {
            hour = hour.max(start + u64::from(w.entry_span()) + u64::from(WAVE_HOUR_TICKS));
            start += u64::from(w.duration);
        }
        let map = &self.map;
        let fields = crate::path::Fields::build(map, &vec![false; map.cells().len()], self.rules.wall.breach_penalty);
        let edge = map.cells().iter().flat_map(|c| map.links(c.id).iter().map(|l| l.cost)).max().unwrap_or(0).max(
            map.cells().iter().flat_map(|c| map.jump_partners(c.id).iter().map(|&p| map.jump_cost(c.id, p))).max().unwrap_or(0),
        );
        let jump_points = map.cells().iter().filter(|c| !map.jump_partners(c.id).is_empty()).count() as u64;
        let ledge = map.cells().iter().flat_map(|c| map.jump_partners(c.id).iter().map(|&p| map.jump_cost(c.id, p))).max().unwrap_or(0);
        let air = &map.air;
        let n = air.ring.len();
        let seg = (0..n).map(|i| air.ring[i].dist(air.ring[(i + 1) % n.max(1)])).max().unwrap_or(0);
        let dive = air.ring.iter().map(|p| p.dist(air.dive_target)).max().unwrap_or(0);
        // ceil(mm x TICK_HZ x 1000 / (speed mm/s x pace permille)).
        let ticks_for = |mm: i64, def: &EnemyDef, pace: i64| -> u64 {
            let per = i64::from(def.speed.max(1)) * pace.max(1);
            ((mm.max(0) * i64::from(TICK_HZ) * 1000 + per - 1) / per) as u64
        };
        let (mut walk, mut leaps) = (0u64, 0u64);
        for def in &self.enemies {
            if def.flies() {
                let way = i64::from(def.circle.1) * i64::from(seg) + i64::from(dive);
                walk = walk.max(ticks_for(way, def, 1000));
                continue;
            }
            let pace = if def.climbs() { i64::from(def.climb_speed.clamp(1, 1000)) } else { 1000 };
            walk = walk.max(ticks_for(i64::from(self.longest_lane(&fields, def)) + i64::from(edge), def, pace));
            if def.leaps && def.jump_chance > 0 {
                leaps = leaps.max(jump_points * ticks_for(i64::from(ledge) + i64::from(def.jump_detour), def, pace));
            }
        }
        RunBound { hour, walk, leaps, ticks: hour + walk + leaps + 1 }
    }

    /// The farthest lane cell from the graveyard on the open slab, for `def`'s way of walking (mm).
    fn longest_lane(&self, fields: &crate::path::Fields, def: &EnemyDef) -> i32 {
        let class = if def.climbs() { crate::path::Class::Climber } else { crate::path::Class::Walker };
        (0..self.map.cells().len())
            .map(|i| fields.remaining(class, def.leaps, CellId(i as u16)))
            .filter(|&d| d != crate::path::UNREACHABLE)
            .max()
            .unwrap_or(0)
    }

    /// Is `cell` fuel?
    pub fn is_fuel(&self, cell: CellId) -> bool {
        self.fuel.binary_search(&cell).is_ok()
    }

    /// Reads `map.json` or `slab_01.json`, `stones.json`, `enemies.json`, `waves.json`, and
    /// optional `theme.json` from `dir`. A folder plays on map 1's built-in slab only when its
    /// `stones.json` says `"slab": "map_1"` (the proving ground's case: `data/proving` holds
    /// only its stones, enemies and waves); otherwise a missing map file is an error naming
    /// `slab_01.json`, and having both `map.json` and `slab_01.json` (or both `"slab": "map_1"`
    /// and a local map file) is refused.
    pub fn load_dir(dir: &Path) -> Result<Content, DataError> {
        let read = |name: &str| {
            std::fs::read_to_string(dir.join(name)).map_err(|e| DataError::new(name, "", ErrorCode::Io, format!("cannot read {}: {e}", dir.join(name).display())))
        };
        let stones = read("stones.json")?;
        let says_map_1 = names_map_1(&stones)?;
        let has_map = dir.join("map.json").is_file();
        let has_slab = dir.join("slab_01.json").is_file();
        if has_map && has_slab {
            return Err(DataError::new("map.json", "", ErrorCode::Invalid, format!("{} has both map.json and slab_01.json: keep one", dir.display())));
        }
        let (map, map_file) = match (has_map, has_slab, says_map_1) {
            (true, false, true) => {
                return Err(DataError::new("stones.json", "slab", ErrorCode::Invalid, format!("says \"{MAP_1}\", but {} has a map.json of its own: keep one", dir.display())));
            }
            (false, true, true) => {
                return Err(DataError::new("stones.json", "slab", ErrorCode::Invalid, format!("says \"{MAP_1}\", but {} has a slab_01.json of its own: keep one", dir.display())));
            }
            (true, false, false) => (read("map.json")?, "map.json"),
            (false, true, false) => (read("slab_01.json")?, "slab_01.json"),
            (false, false, true) => (SLAB_01_JSON.to_owned(), "slab_01.json"),
            _ => (read("slab_01.json")?, "slab_01.json"),
        };
        let theme = if dir.join("theme.json").is_file() { Some(read("theme.json")?) } else { None };
        Content::from_texts_with_theme(&map, &stones, &read("enemies.json")?, &read("waves.json")?, map_file, theme.as_deref())
    }

    pub fn stone_kind(&self, id: &str) -> Option<StoneKind> {
        self.stones.iter().position(|s| s.id == id).map(|i| StoneKind(i as u8))
    }

    pub fn enemy_kind(&self, id: &str) -> Option<EnemyKind> {
        self.enemies.iter().position(|e| e.id == id).map(|i| EnemyKind(i as u8))
    }

    pub fn stone(&self, k: StoneKind) -> &StoneDef {
        &self.stones[usize::from(k.0)]
    }

    pub fn enemy(&self, k: EnemyKind) -> &EnemyDef {
        &self.enemies[usize::from(k.0)]
    }

    /// Ticks from the start of the run to the last wave's start, if nobody calls a wave early.
    pub fn scheduled_ticks(&self) -> u32 {
        self.rules.build_ticks + self.waves[..self.waves.len() - 1].iter().map(|w| w.duration).sum::<u32>()
    }
}

/// The name a `stones.json` gives map 1's built-in slab (`"slab": "map_1"`).
pub const MAP_1: &str = "map_1";
/// Built-in Map 2 id (Frozen Wasteland).
pub const MAP_2: &str = "map_2";
/// Built-in Map 3 id (Volcanic Rift).
pub const MAP_3: &str = "map_3";
/// Built-in Map 4 id (The Sunken Ossuary).
pub const MAP_4: &str = "map_4";

/// Does this `stones.json` say it plays on map 1's built-in slab?
fn names_map_1(stones: &str) -> Result<bool, DataError> {
    let json = parse_json(stones, "stones.json")?;
    let root = parse_root(&json, "stones.json")?;
    Ok(match root.get("slab") {
        None => false,
        Some(_) => root.str("slab")? == MAP_1,
    })
}

fn parse_root<'a>(json: &'a Json, file: &'a str) -> Result<Obj<'a>, DataError> {
    Obj::new(json, file, "")
}

fn parse_json(text: &str, file: &str) -> Result<Json, DataError> {
    Json::parse(text).map_err(|e| DataError::new(file, format!("byte {}", e.offset), ErrorCode::Syntax, e.message))
}

fn glyph(o: &Obj, key: &str) -> Result<char, DataError> {
    let s = o.str(key)?;
    let mut it = s.chars();
    match (it.next(), it.next()) {
        (Some(c), None) if c.is_ascii_graphic() && !"#.jGSx-|B=%".contains(c) => Ok(c),
        _ => Err(o.err(key, ErrorCode::Invalid, "expected one printable ASCII character not used by the map legend (# . j G S x - | B = %)")),
    }
}

fn parse_stones(text: &str, map: &Map) -> Result<(Vec<StoneDef>, Rules, Vec<CellId>), DataError> {
    const F: &str = "stones.json";
    let json = parse_json(text, F)?;
    let root = parse_root(&json, F)?;
    root.only(&["notes", "slab", "edge_reach_m", "sell_refund", "wall", "nature", "elements", "stones"])?;
    if root.get("slab").is_some() && root.str("slab")? != MAP_1 {
        return Err(root.err("slab", ErrorCode::BadChoice, format!("expected \"{MAP_1}\" (map 1's slab, for a folder with no slab_01.json of its own)")));
    }
    let (elements, fuel) = match root.get("elements") {
        None => (Elements::default(), Vec::new()),
        Some(_) => parse_elements(&root.obj("elements")?, map)?,
    };
    let wall = root.obj("wall")?;
    wall.only(&["cost", "hp", "breach_penalty_m"])?;
    let nature = root.obj("nature")?;
    nature.only(&["from_wave", "min_tier", "radius_m", "slow"])?;
    let rules = Rules {
        start_dust: 0,
        tombstones: 0,
        build_ticks: 0,
        early_call_milli_per_s: 0,
        edge_reach: mm(root.num("edge_reach_m", 0.0, 100.0)?),
        refund_percent: specula_core::dmath::round_f64(root.num("sell_refund", 0.0, 1.0)? * 100.0) as i32,
        wall: WallDef {
            cost: wall.int("cost", 0, 100_000)? as i32,
            hp: milli(wall.num("hp", 1.0, 1_000_000.0)?),
            breach_penalty: mm(wall.num_or("breach_penalty_m", 0.0, 0.0, 1000.0)?),
        },
        nature: Nature {
            from_wave: nature.int("from_wave", 1, 1000)? as u16,
            min_tier: (nature.int("min_tier", 1, 10)? - 1) as u8,
            radius: mm(nature.num("radius_m", 0.0, 100.0)?),
            slow: permille(nature.num("slow", 0.0, 0.9)?),
        },
        elements,
    };
    let mut stones: Vec<StoneDef> = Vec::new();
    for (i, s) in root.arr("stones")?.iter().enumerate() {
        let o = Obj::new(s, F, format!("stones[{i}]"))?;
        o.only(&["id", "name", "glyph", "targets", "policy", "attack", "tiers", "notes"])?;
        let id = o.str("id")?.to_owned();
        if stones.iter().any(|s| s.id == id) {
            return Err(o.err("id", ErrorCode::Duplicate, format!("duplicate stone id {id:?}")));
        }
        let g = glyph(&o, "glyph")?;
        if stones.iter().any(|s| s.glyph == g) {
            return Err(o.err("glyph", ErrorCode::Duplicate, format!("glyph '{g}' is already used")));
        }
        let targets = match o.str("targets")? {
            "ground" => Targets::Ground,
            "air" => Targets::Air,
            "both" => Targets::Both,
            _ => return Err(o.err("targets", ErrorCode::BadChoice, "expected \"ground\", \"air\" or \"both\"")),
        };
        let policy = match o.str("policy")? {
            "first" => Policy::First,
            "last" => Policy::Last,
            "strongest" => Policy::Strongest,
            "closest" => Policy::Closest,
            _ => return Err(o.err("policy", ErrorCode::BadChoice, "expected \"first\", \"last\", \"strongest\" or \"closest\"")),
        };
        let attack = match o.str("attack")? {
            "bolt" => Attack::Bolt,
            "lob" => Attack::Lob,
            "pulse" => Attack::Pulse,
            "strike" => Attack::Strike,
            "gust" => Attack::Gust,
            "heave" => Attack::Heave,
            _ => return Err(o.err("attack", ErrorCode::BadChoice, "expected \"bolt\", \"lob\", \"pulse\", \"strike\", \"gust\" or \"heave\"")),
        };
        if attack.is_elemental() && !elements.on {
            return Err(o.err("attack", ErrorCode::Invalid, "an elemental attack needs the file's \"elements\" rules"));
        }
        let mut tiers = Vec::new();
        let tiers_json = o.arr("tiers")?;
        if !(1..=5).contains(&tiers_json.len()) {
            return Err(o.err("tiers", ErrorCode::OutOfRange, "needs 1..=5 tiers"));
        }
        for (t, tj) in tiers_json.iter().enumerate() {
            let to = Obj::new(tj, F, o.path(&format!("tiers[{t}]")))?;
            const EL_KEYS: [&str; 17] = [
                "burn_dps",
                "burn_s",
                "chain",
                "chain_m",
                "chain_keep",
                "wet_bonus",
                "chill",
                "freeze_s",
                "shatter",
                "push_m",
                "push_s",
                "line",
                "stagger_s",
                "rubble",
                "ward_roots",
                "wet_s",
                "aura_boost",
            ];
            let mut keys = vec!["cost", "range_m", "cooldown_s", "damage", "projectile_mps", "splash_m", "slow", "slow_s"];
            if elements.on {
                keys.extend(EL_KEYS);
            }
            to.only(&keys)?;
            read_by(&to, attack)?;
            let el = if elements.on { parse_tier_el(&to)? } else { TierEl::default() };
            let tier = Tier {
                cost: to.int("cost", 0, 100_000)? as i32,
                range: mm(to.num("range_m", 0.5, 100.0)?),
                cooldown: ticks(to.num("cooldown_s", 1.0 / f64::from(TICK_HZ), 600.0)?),
                damage: milli(to.num_or("damage", 0.0, 0.0, 100_000.0)?),
                projectile_speed: mm(to.num_or("projectile_mps", 0.0, 0.0, 1000.0)?) / TICK_HZ as i32,
                splash: mm(to.num_or("splash_m", 0.0, 0.0, 100.0)?),
                slow: permille(to.num_or("slow", 0.0, 0.0, 0.9)?),
                slow_ticks: ticks(to.num_or("slow_s", 0.0, 0.0, 600.0)?),
                el,
            };
            check_tier(&to, attack, &tier)?;
            tiers.push(tier);
        }
        stones.push(StoneDef { id, name: o.str("name")?.to_owned(), glyph: g, targets, policy, attack, tiers });
    }
    if stones.is_empty() || stones.len() > 64 {
        return Err(root.err("stones", ErrorCode::OutOfRange, "needs 1..=64 stones"));
    }
    Ok((stones, rules, fuel))
}

/// The shortest time between two strikes of one storm stone: 10 ticks, so one stone never
/// strikes more than three times a second (VFX.md, EFFECTUS.md question 5). The rules hold it for
/// one stone only: how often several strike together is gameplay, and what a person sees of
/// it is held by the engine's flash governor (DESIGN.md, "Elemental stones").
pub const MIN_STRIKE_TICKS: u32 = TICK_HZ / 3;

/// The keys of a tier that only some attacks read: a key given to an attack that never reads
/// it is refused (it would be silently ignored), naming the key and the attack.
const READ_BY: [(&str, &[Attack]); 20] = {
    use Attack::*;
    [
        ("projectile_mps", &[Bolt, Lob]),
        ("splash_m", &[Bolt, Lob]),
        ("slow", &[Bolt, Lob, Pulse]),
        ("slow_s", &[Bolt, Lob, Pulse]),
        ("burn_dps", &[Bolt, Lob]),
        ("burn_s", &[Bolt, Lob]),
        ("chill", &[Bolt, Lob]),
        ("freeze_s", &[Bolt, Lob]),
        ("shatter", &[Bolt, Lob]),
        ("wet_s", &[Bolt, Lob, Pulse]),
        ("aura_boost", &[Pulse]),
        ("chain", &[Strike]),
        ("chain_m", &[Strike]),
        ("chain_keep", &[Strike]),
        ("wet_bonus", &[Strike]),
        ("push_m", &[Gust]),
        ("push_s", &[Gust]),
        ("line", &[Heave]),
        ("stagger_s", &[Heave]),
        ("rubble", &[Heave]),
    ]
};

fn attack_name(a: Attack) -> &'static str {
    match a {
        Attack::Bolt => "bolt",
        Attack::Lob => "lob",
        Attack::Pulse => "pulse",
        Attack::Strike => "strike",
        Attack::Gust => "gust",
        Attack::Heave => "heave",
    }
}

fn read_by(to: &Obj, attack: Attack) -> Result<(), DataError> {
    for (key, by) in READ_BY {
        if to.get(key).is_some() && !by.contains(&attack) {
            let names: Vec<&str> = by.iter().map(|&a| attack_name(a)).collect();
            return Err(to.err(key, ErrorCode::Invalid, format!("a {} does not read {key} (it is read by: {})", attack_name(attack), names.join(", "))));
        }
    }
    Ok(())
}

fn check_tier(to: &Obj, attack: Attack, tier: &Tier) -> Result<(), DataError> {
    let el = &tier.el;
    let needs_projectile = matches!(attack, Attack::Bolt | Attack::Lob);
    if needs_projectile && tier.projectile_speed <= 0 {
        return Err(to.err("projectile_mps", ErrorCode::Invalid, "bolts and lobs need a projectile speed of at least 0.03 m/s"));
    }
    if attack == Attack::Lob && tier.splash <= 0 {
        return Err(to.err("splash_m", ErrorCode::Invalid, "a lob needs a splash radius"));
    }
    match attack {
        Attack::Gust => {
            // The owner (2026-11-24): the wind does no damage; it works by pushing.
            if tier.damage != 0 || tier.slow != 0 || el.burn != 0 || el.chill != 0 {
                return Err(to.err("damage", ErrorCode::Invalid, "a gust deals nothing: no damage, slow, burn or chill (it pushes)"));
            }
            if el.push <= 0 || el.push_ticks == 0 {
                return Err(to.err("push_m", ErrorCode::Invalid, "a gust needs push_m and push_s"));
            }
        }
        Attack::Strike => {
            if tier.damage <= 0 {
                return Err(to.err("damage", ErrorCode::Invalid, "a strike needs damage"));
            }
            if tier.cooldown < MIN_STRIKE_TICKS {
                return Err(to.err("cooldown_s", ErrorCode::OutOfRange, "a strike's cooldown is at least 10 ticks (seconds are rounded to ticks at 30 a second, so 0.317 s is the least): one stone never strikes more than three times a second"));
            }
            if el.chain > 0 && el.chain_range <= 0 {
                return Err(to.err("chain_m", ErrorCode::Invalid, "a chain needs chain_m"));
            }
        }
        Attack::Heave => {
            if el.line == 0 {
                return Err(to.err("line", ErrorCode::Invalid, "a heave needs line (lane cells, 1..=8)"));
            }
            if (el.rubble_hp > 0) != (el.rubble_ticks > 0) {
                return Err(to.err("rubble", ErrorCode::Invalid, "rubble needs both hp and s"));
            }
        }
        _ => {
            if tier.damage == 0 && tier.slow == 0 && el.chill == 0 && el.burn == 0 && !el.ward_roots {
                return Err(to.err("damage", ErrorCode::Invalid, "a tier must deal damage, slow or ward roots"));
            }
        }
    }
    if el.chill > 0 && el.freeze_ticks == 0 {
        return Err(to.err("freeze_s", ErrorCode::Invalid, "chill needs freeze_s (how long a freeze lasts)"));
    }
    if (el.burn > 0) != (el.burn_ticks > 0) {
        return Err(to.err("burn_s", ErrorCode::Invalid, "a burn needs both burn_dps and burn_s"));
    }
    if el.push > 0 && attack != Attack::Gust {
        return Err(to.err("push_m", ErrorCode::Invalid, "only a gust pushes"));
    }
    Ok(())
}

fn parse_tier_el(to: &Obj) -> Result<TierEl, DataError> {
    let rubble = match to.get("rubble") {
        None => (0, 0),
        Some(_) => {
            let r = to.obj("rubble")?;
            r.only(&["hp", "s"])?;
            (milli(r.num("hp", 1.0, 100_000.0)?), ticks(r.num("s", 0.1, 120.0)?))
        }
    };
    Ok(TierEl {
        burn: milli(to.num_or("burn_dps", 0.0, 0.0, 10_000.0)?) / TICK_HZ as i32,
        burn_ticks: ticks(to.num_or("burn_s", 0.0, 0.0, 60.0)?),
        chain: to.int_or("chain", 0, 0, 8)? as u8,
        chain_range: mm(to.num_or("chain_m", 0.0, 0.0, 20.0)?),
        chain_keep: permille(to.num_or("chain_keep", 1.0, 0.0, 1.0)?),
        wet_bonus: permille(to.num_or("wet_bonus", 0.0, 0.0, 5.0)?),
        chill: permille(to.num_or("chill", 0.0, 0.0, 1.0)?),
        freeze_ticks: ticks(to.num_or("freeze_s", 0.0, 0.0, 30.0)?),
        shatter: permille(to.num_or("shatter", 0.0, 0.0, 5.0)?),
        push: mm(to.num_or("push_m", 0.0, 0.0, 30.0)?),
        push_ticks: ticks(to.num_or("push_s", 0.0, 0.0, 5.0)?),
        line: to.int_or("line", 0, 0, 8)? as u8,
        stagger_ticks: ticks(to.num_or("stagger_s", 0.0, 0.0, 10.0)?),
        rubble_hp: rubble.0,
        rubble_ticks: rubble.1,
        ward_roots: to.bool_or("ward_roots", false)?,
        wet_ticks: ticks(to.num_or("wet_s", 0.0, 0.0, 60.0)?),
        aura_boost: permille(to.num_or("aura_boost", 0.0, 0.0, 1.0)?),
    })
}

/// `stones.json` `elements`: the elements' rules and the cells that burn.
fn parse_elements(o: &Obj, map: &Map) -> Result<(Elements, Vec<CellId>), DataError> {
    o.only(&[
        "notes",
        "spread_s",
        "mob_reach_m",
        "cell_reach_m",
        "cell_heat",
        "cell_burn_s",
        "catch_dps",
        "catch_s",
        "wet_s",
        "lean",
        "gust_s",
        "chill_fade_s",
        "shove_fade",
        "roots_burn",
        "root_burn_s",
        "root_regrow_s",
        "fuel",
    ])?;
    let spread_ticks = ticks(o.num("spread_s", 0.1, 10.0)?).max(1);
    let fade = ticks(o.num("chill_fade_s", 0.5, 60.0)?).max(1);
    let roots_burn = o.bool_or("roots_burn", false)?;
    let root_burn_ticks = ticks(o.num_or("root_burn_s", 6.0, 0.1, 600.0)?).max(1);
    let root_regrow_ticks = ticks(o.num_or("root_regrow_s", 15.0, 0.1, 600.0)?).max(1);
    let el = Elements {
        on: true,
        spread_ticks,
        mob_reach: mm(o.num("mob_reach_m", 0.0, 10.0)?),
        cell_reach: mm(o.num("cell_reach_m", 0.0, 10.0)?),
        cell_heat: permille(o.num("cell_heat", 0.0, 1.0)?),
        cell_burn_ticks: ticks(o.num("cell_burn_s", 0.1, 600.0)?),
        cell_burn: milli(o.num("catch_dps", 0.0, 10_000.0)?) / TICK_HZ as i32,
        catch_ticks: ticks(o.num("catch_s", 0.1, 60.0)?),
        wet_ticks: ticks(o.num("wet_s", 0.0, 120.0)?),
        lean: permille(o.num("lean", 0.0, 0.95)?),
        gust_ticks: ticks(o.num("gust_s", 0.0, 60.0)?),
        chill_fade: (1000 / fade as i32).max(1),
        // At least 0.05: without a fade repeated gusts can hold the dead for ever (the first
        // proving sweep's stall), so a file that leaves it out gets the proving ground's 0.25;
        // at 1 an enemy feels only its first shove.
        shove_fade: permille(o.num_or("shove_fade", 0.25, 0.05, 1.0)?),
        roots_burn,
        root_burn_ticks,
        root_regrow_ticks,
    };
    let mut fuel = Vec::new();
    for (i, f) in o.arr("fuel")?.iter().enumerate() {
        let s = f.as_str().ok_or_else(|| o.err("fuel", ErrorCode::BadType, "expected names: \"grass\", a cell (\"top:9,15\") or a straight run (\"top:9,13..top:9,17\")"))?;
        let bad = |why: String| DataError::new("stones.json", format!("elements.fuel[{i}]"), ErrorCode::UnknownRef, why);
        if s == "grass" {
            fuel.extend(crate::fuel::grass_cells(map));
        } else if let Some((a, b)) = s.split_once("..") {
            let (a, b) = (map.cell_ref(a).ok_or_else(|| bad(format!("no cell {a:?}")))?, map.cell_ref(b).ok_or_else(|| bad(format!("no cell {b:?}")))?);
            let (ca, cb) = (map.cell(a), map.cell(b));
            if ca.face != cb.face || (ca.col != cb.col && ca.row != cb.row) {
                return Err(bad(format!("{s:?} is not a straight run on one face")));
            }
            for c in map.cells() {
                if c.face == ca.face && c.col >= ca.col.min(cb.col) && c.col <= ca.col.max(cb.col) && c.row >= ca.row.min(cb.row) && c.row <= ca.row.max(cb.row) {
                    fuel.push(c.id);
                }
            }
        } else {
            fuel.push(map.cell_ref(s).ok_or_else(|| bad(format!("no cell {s:?}")))?);
        }
    }
    fuel.sort();
    fuel.dedup();
    // As many cells may burn as the slab has: what the app can draw of them is the app's
    // budget, not a rule (it draws the fuel first and says what it leaves out).
    Ok((el, fuel))
}

/// Cross-file checks of the elements: an exploder must be able to break walls (it seeks them).
fn check_elements(c: &Content) -> Result<(), DataError> {
    for (i, e) in c.enemies.iter().enumerate() {
        if (e.sapper || e.burst.is_some()) && !c.rules.elements.on {
            return Err(DataError::new("enemies.json", format!("enemies[{i}]"), ErrorCode::Invalid, "sappers and bursts need stones.json's \"elements\" rules"));
        }
        if e.sapper && e.flies() {
            return Err(DataError::new("enemies.json", format!("enemies[{i}].sapper"), ErrorCode::Invalid, "a flyer never meets a wall"));
        }
    }
    Ok(())
}

fn parse_enemies(text: &str) -> Result<Vec<EnemyDef>, DataError> {
    const F: &str = "enemies.json";
    let json = parse_json(text, F)?;
    let root = parse_root(&json, F)?;
    root.only(&["notes", "enemies"])?;
    let list = root.arr("enemies")?;
    if list.is_empty() || list.len() > 64 {
        return Err(root.err("enemies", ErrorCode::OutOfRange, "needs 1..=64 enemies"));
    }
    let ids: Vec<&str> = list.iter().map(|e| e.get("id").and_then(Json::as_str).unwrap_or("")).collect();
    let mut out: Vec<EnemyDef> = Vec::new();
    for (i, e) in list.iter().enumerate() {
        let o = Obj::new(e, F, format!("enemies[{i}]"))?;
        o.only(&[
            "id", "name", "glyph", "hp", "speed_mps", "movement", "climb_speed", "jump", "circle_points", "dust", "tombstones", "wall_dps",
            "summon", "notes", "mass", "sapper", "explode", "shield",
        ])?;
        let shield = match o.get("shield") {
            None => None,
            Some(_) => {
                let sh = o.obj("shield")?;
                sh.only(&["hp", "every_s"])?;
                Some(Shield {
                    hp: milli(sh.num("hp", 1.0, 100_000.0)?),
                    every: ticks(sh.num("every_s", 0.5, 600.0)?).max(1),
                })
            }
        };
        let burst = match o.get("explode") {
            None => None,
            Some(_) => {
                let b = o.obj("explode")?;
                b.only(&["radius_m", "damage", "push_m", "fuse_s"])?;
                Some(Burst {
                    radius: mm(b.num("radius_m", 0.5, 10.0)?),
                    damage: milli(b.num_or("damage", 0.0, 0.0, 10_000.0)?),
                    push: mm(b.num_or("push_m", 0.0, 0.0, 10.0)?),
                    fuse: ticks(b.num("fuse_s", 0.0, 30.0)?),
                })
            }
        };
        let id = o.str("id")?.to_owned();
        if out.iter().any(|d| d.id == id) {
            return Err(o.err("id", ErrorCode::Duplicate, format!("duplicate enemy id {id:?}")));
        }
        let movement = match o.str("movement")? {
            "walker" => Movement::Walker,
            "climber" => Movement::Climber,
            "flyer" => Movement::Flyer,
            _ => return Err(o.err("movement", ErrorCode::BadChoice, "expected \"walker\", \"climber\" or \"flyer\"")),
        };
        let (leaps, jump_chance, jump_detour) = match o.get("jump") {
            None => (false, 0, 0),
            Some(j) => {
                let jo = Obj::new(j, F, o.path("jump"))?;
                jo.only(&["chance", "max_detour_m"])?;
                if movement == Movement::Flyer {
                    return Err(o.err("jump", ErrorCode::Invalid, "flyers don't lane-jump"));
                }
                let chance = jo.num("chance", 0.0, 1.0)?;
                if chance > 0.0 && permille(chance) == 0 {
                    return Err(jo.err("chance", ErrorCode::OutOfRange, format!("{chance} rounds to 0 per mille: use 0 or at least 0.001")));
                }
                (true, permille(chance), mm(jo.num_or("max_detour_m", 0.0, 0.0, 1000.0)?))
            }
        };
        let pair = |key: &str, min: i64, max: i64| -> Result<(i64, i64), DataError> {
            let a = o.arr(key)?;
            let want = format!("expected [min, max] integers with {min} <= min <= max <= {max}");
            match (a.first().and_then(Json::as_i64), a.get(1).and_then(Json::as_i64), a.len()) {
                (Some(lo), Some(hi), 2) if min <= lo && lo <= hi && hi <= max => Ok((lo, hi)),
                (Some(_), Some(_), 2) => Err(o.err(key, ErrorCode::OutOfRange, want)),
                _ => Err(o.err(key, ErrorCode::BadType, want)),
            }
        };
        let circle = if movement == Movement::Flyer {
            let (lo, hi) = pair("circle_points", 0, 1000)?;
            (lo as u16, hi as u16)
        } else {
            (0, 0)
        };
        let (dlo, dhi) = pair("dust", 0, 10_000)?;
        // Ground enemies must be able to break a wall: at least one milli-HP per tick, or a full
        // block would stall the game. Flyers never touch walls.
        let wall_damage = if movement == Movement::Flyer {
            if o.get("wall_dps").is_some() {
                return Err(o.err("wall_dps", ErrorCode::Invalid, "flyers ignore walls; remove wall_dps"));
            }
            0
        } else {
            milli(o.num("wall_dps", 0.1, 30_000.0)?) / TICK_HZ as i32
        };
        let summon = match o.get("summon") {
            None => None,
            Some(s) => {
                let so = Obj::new(s, F, o.path("summon"))?;
                so.only(&["enemy", "every_s", "count"])?;
                let target = so.str("enemy")?;
                let k = ids.iter().position(|&x| x == target).ok_or_else(|| so.err("enemy", ErrorCode::UnknownRef, format!("no enemy {target:?}")))?;
                if k == i {
                    return Err(so.err("enemy", ErrorCode::Invalid, "an enemy can't summon itself"));
                }
                Some(Summon { enemy: EnemyKind(k as u8), every: ticks(so.num("every_s", 0.1, 600.0)?), count: so.int("count", 1, 100)? as u16 })
            }
        };
        out.push(EnemyDef {
            id,
            name: o.str("name")?.to_owned(),
            glyph: glyph(&o, "glyph")?,
            hp: milli(o.num("hp", 0.001, 100_000.0)?),
            speed: mm(o.num("speed_mps", 0.01, 100.0)?),
            movement,
            climb_speed: permille(o.num_or("climb_speed", 1.0, 0.05, 2.0)?),
            leaps,
            jump_chance,
            jump_detour,
            circle,
            dust: (dlo as i32, dhi as i32),
            tombstones: o.int("tombstones", 0, 1000)? as i32,
            wall_damage,
            summon,
            mass: permille(o.num_or("mass", 1.0, 0.1, 100.0)?),
            sapper: match o.get("sapper") {
                None => false,
                Some(v) => v.as_bool().ok_or_else(|| o.err("sapper", ErrorCode::BadType, "expected true or false"))?,
            },
            burst,
            shield,
        });
    }
    // Summons appear on the summoner's cell, so they must be able to stand and route there: a
    // flyer would need an air entry, and a walker summoned on a cliff could never move.
    for (i, e) in out.iter().enumerate() {
        if let Some(s) = e.summon {
            let child = &out[usize::from(s.enemy.0)];
            let reason = if child.flies() || e.flies() {
                Some("summoner and summoned must both walk or climb")
            } else if e.climbs() && !child.climbs() {
                Some("a climber can only summon climbers (a walker summoned on a cliff can't move)")
            } else {
                None
            };
            if let Some(reason) = reason {
                return Err(DataError::new(F, format!("enemies[{i}].summon.enemy"), ErrorCode::Invalid, reason));
            }
        }
    }
    Ok(out)
}

fn parse_waves(text: &str, map: &Map, enemies: &[EnemyDef], rules: &mut Rules) -> Result<Vec<WaveDef>, DataError> {
    const F: &str = "waves.json";
    let json = parse_json(text, F)?;
    let root = parse_root(&json, F)?;
    root.only(&["notes", "start_dust", "tombstones", "build_time_s", "early_call_dust_per_s", "waves"])?;
    rules.start_dust = root.int("start_dust", 0, 1_000_000)? as i32;
    rules.tombstones = root.int("tombstones", 1, 1000)? as i32;
    rules.build_ticks = ticks(root.num("build_time_s", 0.0, 3600.0)?);
    rules.early_call_milli_per_s = milli(root.num_or("early_call_dust_per_s", 0.0, 0.0, 1000.0)?);
    let list = root.arr("waves")?;
    if list.is_empty() || list.len() > 1000 {
        return Err(root.err("waves", ErrorCode::OutOfRange, "needs 1..=1000 waves"));
    }
    let mut waves = Vec::new();
    for (wi, w) in list.iter().enumerate() {
        let o = Obj::new(w, F, format!("waves[{wi}]"))?;
        o.only(&["duration_s", "income", "hp", "groups", "notes"])?;
        let mut groups = Vec::new();
        for (gi, g) in o.arr("groups")?.iter().enumerate() {
            let go = Obj::new(g, F, o.path(&format!("groups[{gi}]")))?;
            go.only(&["enemy", "count", "from", "start_s", "every_s"])?;
            let eid = go.str("enemy")?;
            let k = enemies.iter().position(|e| e.id == eid).ok_or_else(|| go.err("enemy", ErrorCode::UnknownRef, format!("no enemy {eid:?}")))?;
            let def = &enemies[k];
            let from = spawn_points(&go, map, def)?;
            groups.push(Group {
                enemy: EnemyKind(k as u8),
                count: go.int("count", 1, 10_000)? as u16,
                from,
                start: ticks(go.num_or("start_s", 0.0, 0.0, 3600.0)?),
                every: ticks(go.num_or("every_s", 1.0, 0.0, 3600.0)?),
            });
        }
        waves.push(WaveDef {
            duration: ticks(o.num("duration_s", 1.0, 3600.0)?),
            income: o.int_or("income", 0, 0, 100_000)? as i32,
            hp_scale: permille(o.num_or("hp", 1.0, 0.01, 20.0)?),
            groups,
        });
    }
    Ok(waves)
}

/// Every cell a summoner can stand on must let its summons reach the graveyard (by walking,
/// climbing or leaping, as they can; walls ignored, since breaking them is always an option).
/// Otherwise a summon could be born somewhere it can never leave: a leaping summoner on a
/// ledge-only island summoning walkers, say. Ordinary spawns are covered by the map's own check.
fn check_summons(map: &Map, enemies: &[EnemyDef]) -> Result<(), DataError> {
    for (i, e) in enemies.iter().enumerate() {
        let Some(s) = e.summon else { continue };
        let child = &enemies[usize::from(s.enemy.0)];
        let starts: Vec<CellId> = map.spawns.iter().filter(|sp| e.climbs() || !sp.climbers_only).map(|sp| sp.cell).collect();
        let stands = map.component(&starts, e.climbs(), e.leaps);
        let ok = map.component(&map.graveyard, child.climbs(), child.leaps);
        if let Some(c) = map.cells().iter().find(|c| stands[c.id.index()] && !ok[c.id.index()]) {
            return Err(DataError::new(
                "enemies.json",
                format!("enemies[{i}].summon.enemy"),
                ErrorCode::Unreachable,
                format!("{} can stand on {}, but a {} summoned there can't reach the graveyard", e.id, map.cell_name(c.id), child.id),
            ));
        }
    }
    Ok(())
}

/// The content hash: everything that changes the simulation or what a recording's commands
/// mean, in a fixed order. Display names, glyphs, `notes`, whitespace and key order are left
/// out, so editing them doesn't invalidate recordings or pinned hashes.
pub fn content_hash(c: &Content) -> u64 {
    hash_of(c, true)
}

/// The hash `c` had before its props blocked building: what saves and recordings made before
/// map 1's props (2026-11-06) carry, so a refusal can say so.
pub fn content_hash_without_props(c: &Content) -> u64 {
    hash_of(c, false)
}

fn hash_of(c: &Content, props: bool) -> u64 {
    let mut h = StableHasher::with_seed(0x5e9_c1a);
    let i = |h: &mut StableHasher, v: i64| h.write_i64(v);
    let pos = |h: &mut StableHasher, p: crate::fixed::Pos| {
        for v in [p.x, p.y, p.z] {
            h.write_i64(i64::from(v));
        }
    };
    let m = &c.map;
    for v in [m.cell_mm, m.cliff_row_mm, m.half_x, m.half_z] {
        i(&mut h, i64::from(v));
    }
    h.write_u64(m.faces().len() as u64);
    for g in m.faces() {
        for v in [g.face as u8, g.cols, g.rows] {
            h.write_u8(v);
        }
    }
    h.write_u64(m.cells().len() as u64);
    for cell in m.cells() {
        h.write_u8(cell.kind as u8);
        pos(&mut h, cell.pos);
    }
    h.write_u64(m.spawns.len() as u64);
    for s in &m.spawns {
        h.write_u32(u32::from(s.cell.0));
        h.write_bool(s.climbers_only);
    }
    i(&mut h, i64::from(m.air.altitude));
    i(&mut h, i64::from(m.air.ring_half));
    pos(&mut h, m.air.dive_target);
    h.write_u64(m.air.ring.len() as u64);
    for &p in &m.air.ring {
        pos(&mut h, p);
    }
    h.write_u64(m.air.entries.len() as u64);
    for &e in &m.air.entries {
        h.write_u32(u32::from(e));
    }
    // Props change the rules only where they block building: those cells (a map without
    // blocking props hashes as before props existed; moving dressing changes nothing).
    let blocked: Vec<u16> = m.cells().iter().filter(|cell| props && m.blocking_prop(cell.id).is_some()).map(|cell| cell.id.0).collect();
    if !blocked.is_empty() {
        h.write_str("blocks_build");
        h.write_u64(blocked.len() as u64);
        for b in blocked {
            h.write_u32(u32::from(b));
        }
    }
    h.write_u64(c.stones.len() as u64);
    for s in &c.stones {
        h.write_str(&s.id);
        for v in [s.targets as u8, s.policy as u8, s.attack as u8, s.tiers.len() as u8] {
            h.write_u8(v);
        }
        for t in &s.tiers {
            for v in [t.cost, t.range, t.damage, t.projectile_speed, t.splash, t.slow] {
                i(&mut h, i64::from(v));
            }
            h.write_u32(t.cooldown);
            h.write_u32(t.slow_ticks);
        }
    }
    h.write_u64(c.enemies.len() as u64);
    for e in &c.enemies {
        h.write_str(&e.id);
        h.write_u8(e.movement as u8);
        h.write_bool(e.leaps);
        for v in [e.hp, e.speed, e.climb_speed, e.jump_chance, e.jump_detour, e.dust.0, e.dust.1, e.tombstones, e.wall_damage] {
            i(&mut h, i64::from(v));
        }
        h.write_u32(u32::from(e.circle.0));
        h.write_u32(u32::from(e.circle.1));
        h.write_bool(e.summon.is_some());
        if let Some(s) = e.summon {
            h.write_u8(s.enemy.0);
            h.write_u32(s.every);
            h.write_u32(u32::from(s.count));
        }
    }
    h.write_u64(c.waves.len() as u64);
    for w in &c.waves {
        h.write_u32(w.duration);
        i(&mut h, i64::from(w.income));
        i(&mut h, i64::from(w.hp_scale));
        h.write_u64(w.groups.len() as u64);
        for g in &w.groups {
            h.write_u8(g.enemy.0);
            h.write_u32(u32::from(g.count));
            h.write_u32(g.start);
            h.write_u32(g.every);
            h.write_u64(g.from.len() as u64);
            for p in &g.from {
                match *p {
                    SpawnPoint::Ground(k) => {
                        h.write_u8(0);
                        h.write_u32(u32::from(k));
                    }
                    SpawnPoint::Air(k) => {
                        h.write_u8(1);
                        h.write_u32(u32::from(k));
                    }
                }
            }
        }
    }
    let r = &c.rules;
    for v in [
        r.start_dust,
        r.tombstones,
        r.early_call_milli_per_s,
        r.edge_reach,
        r.refund_percent,
        r.wall.cost,
        r.wall.hp,
        r.wall.breach_penalty,
        r.nature.radius,
        r.nature.slow,
    ] {
        i(&mut h, i64::from(v));
    }
    h.write_u32(r.build_ticks);
    h.write_u32(u32::from(r.nature.from_wave));
    h.write_u8(r.nature.min_tier);
    // The elements, only when the content has any: the shipped maps hash as before them.
    if c.elemental() {
        h.write_str("elements");
        // Shoves fade geometrically and one at a time (the rules of 2026-11-28): content hashed
        // under the earlier fade is not this content.
        h.write_str("shove series");
        let e = &r.elements;
        h.write_bool(e.on);
        for v in [e.spread_ticks, e.cell_burn_ticks, e.catch_ticks, e.wet_ticks, e.gust_ticks] {
            h.write_u32(v);
        }
        for v in [e.mob_reach, e.cell_reach, e.cell_heat, e.cell_burn, e.lean, e.chill_fade, e.shove_fade] {
            i(&mut h, i64::from(v));
        }
        h.write_u64(c.fuel.len() as u64);
        for f in &c.fuel {
            h.write_u32(u32::from(f.0));
        }
        for s in &c.stones {
            for t in &s.tiers {
                let el = &t.el;
                for v in [el.burn, el.chain_range, el.chain_keep, el.wet_bonus, el.chill, el.shatter, el.push, el.rubble_hp] {
                    i(&mut h, i64::from(v));
                }
                for v in [el.burn_ticks, el.freeze_ticks, el.push_ticks, el.stagger_ticks, el.rubble_ticks] {
                    h.write_u32(v);
                }
                h.write_u8(el.chain);
                h.write_u8(el.line);
            }
        }
        for e in &c.enemies {
            i(&mut h, i64::from(e.mass));
            h.write_bool(e.sapper);
            h.write_bool(e.burst.is_some());
            if let Some(b) = e.burst {
                for v in [b.radius, b.damage, b.push] {
                    i(&mut h, i64::from(v));
                }
                h.write_u32(b.fuse);
            }
        }
        // Only hashed when active, so Map 1 and the proving ground keep their exact content hashes.
        if e.roots_burn {
            h.write_str("roots_burn");
            h.write_u32(e.root_burn_ticks);
            h.write_u32(e.root_regrow_ticks);
        }
        if c.stones.iter().any(|s| s.tiers.iter().any(|t| t.el.ward_roots)) {
            h.write_str("ward_roots");
            for s in &c.stones {
                for t in &s.tiers {
                    h.write_bool(t.el.ward_roots);
                }
            }
        }
        if c.stones.iter().any(|s| s.tiers.iter().any(|t| t.el.wet_ticks > 0 || t.el.aura_boost > 0)) {
            h.write_str("wet_aura");
            for s in &c.stones {
                for t in &s.tiers {
                    h.write_u32(t.el.wet_ticks);
                    i(&mut h, i64::from(t.el.aura_boost));
                }
            }
        }
        if c.has_shields() {
            h.write_str("shields");
            for e in &c.enemies {
                h.write_bool(e.shield.is_some());
                if let Some(sh) = e.shield {
                    i(&mut h, i64::from(sh.hp));
                    h.write_u32(sh.every);
                }
            }
        }
    }
    h.finish()
}

/// `"from"`: `"gorges"`, `"cliffs"`, `"bottom"`, `"ground"` (all), `"air"`, a spawn name, or a list of names.
fn spawn_points(go: &Obj, map: &Map, def: &EnemyDef) -> Result<Vec<SpawnPoint>, DataError> {
    let names: Vec<&str> = match go.req("from")? {
        Json::Str(s) => vec![s.as_str()],
        Json::Arr(a) => a.iter().map(|v| v.as_str().ok_or_else(|| go.err("from", ErrorCode::BadType, "expected spawn names"))).collect::<Result<_, _>>()?,
        _ => return Err(go.err("from", ErrorCode::BadType, "expected a spawn name, a list of names, \"gorges\", \"cliffs\", \"bottom\", \"ground\" or \"air\"")),
    };
    if def.flies() {
        if names != ["air"] {
            return Err(go.err("from", ErrorCode::Invalid, format!("{} flies: use \"air\"", def.id)));
        }
        return Ok((0..map.air.entries.len() as u16).map(SpawnPoint::Air).collect());
    }
    let mut out = Vec::new();
    for n in names {
        let pick = |f: &dyn Fn(&crate::map::Spawn) -> bool| map.spawns.iter().enumerate().filter(|(_, s)| f(s)).map(|(i, _)| SpawnPoint::Ground(i as u16)).collect::<Vec<_>>();
        match n {
            "gorges" => out.extend(pick(&|s| !s.climbers_only)),
            "cliffs" => out.extend(pick(&|s| map.cell(s.cell).face.is_cliff())),
            "bottom" => out.extend(pick(&|s| map.cell(s.cell).face.is_bottom())),
            "ground" => out.extend(pick(&|_| true)),
            "air" => return Err(go.err("from", ErrorCode::Invalid, format!("{} doesn't fly", def.id))),
            name => {
                let i = map.spawns.iter().position(|s| s.name == name).ok_or_else(|| go.err("from", ErrorCode::UnknownRef, format!("no spawn named {name:?}")))?;
                out.push(SpawnPoint::Ground(i as u16));
            }
        }
    }
    if !def.climbs() {
        if let Some(SpawnPoint::Ground(i)) = out.iter().find(|p| matches!(p, SpawnPoint::Ground(i) if map.spawns[usize::from(*i)].climbers_only)) {
            let sp = &map.spawns[usize::from(*i)];
            let where_is = if map.cell(sp.cell).face.is_bottom() { "is on the bottom face (requires climbing)" } else { "is a cliff base" };
            return Err(go.err("from", ErrorCode::Invalid, format!("{} can't climb, but {} {where_is}", def.id, sp.name)));
        }
    }
    if out.is_empty() {
        return Err(go.err("from", ErrorCode::Invalid, "no spawn points"));
    }
    out.sort_by_key(|p| match p {
        SpawnPoint::Ground(i) | SpawnPoint::Air(i) => *i,
    });
    out.dedup();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(file: &str, from: &str, to: &str) -> Result<Content, DataError> {
        let swap = |name: &str, text: &str| {
            // Git may have checked the data out with CRLF; the fixtures are written with LF.
            let text = text.replace("\r\n", "\n");
            if name == file {
                assert!(text.contains(from), "test fixture: {from:?} not in {file}");
                text.replacen(from, to, 1)
            } else {
                text.to_owned()
            }
        };
        Content::from_texts(
            &swap("slab_01.json", SLAB_01_JSON),
            &swap("stones.json", STONES_JSON),
            &swap("enemies.json", ENEMIES_JSON),
            &swap("waves.json", WAVES_JSON),
        )
    }

    #[test]
    fn builtin_content_converts_units_once() {
        let c = Content::builtin();
        let warding = c.stone(c.stone_kind("warding").unwrap());
        assert_eq!((warding.tiers.len(), warding.glyph, warding.policy, warding.attack), (3, 'W', Policy::First, Attack::Bolt));
        let t = warding.tiers[0];
        assert_eq!((t.cost, t.range, t.cooldown, t.damage, t.projectile_speed), (50, 7_000, 24, 10_000, 666));
        let pillar = c.stone(c.stone_kind("rune_pillar").unwrap());
        assert_eq!((pillar.attack, pillar.tiers[0].slow, pillar.tiers[0].slow_ticks), (Attack::Pulse, 350, 45));
        assert_eq!(c.stone(c.stone_kind("sky_obelisk").unwrap()).targets, Targets::Air);
        let sh = c.enemy(c.enemy_kind("shambler").unwrap());
        assert_eq!((sh.hp, sh.speed, sh.movement, sh.climb_speed, sh.wall_damage), (55_000, 800, Movement::Climber, 600, 400));
        let runner = c.enemy(c.enemy_kind("runner").unwrap());
        assert_eq!((runner.jump_chance, runner.jump_detour, runner.movement), (400, 4_000, Movement::Walker));
        assert_eq!(c.enemy(c.enemy_kind("wraith").unwrap()).circle, (6, 14));
        let boss = c.enemy(c.enemy_kind("colossus").unwrap());
        assert_eq!(boss.summon, Some(Summon { enemy: c.enemy_kind("shambler").unwrap(), every: 210, count: 2 }));
        let r = c.rules;
        assert_eq!((r.start_dust, r.tombstones, r.build_ticks, r.early_call_milli_per_s), (150, 10, 900, 500));
        assert_eq!((r.edge_reach, r.refund_percent, r.wall.cost, r.wall.hp, r.wall.breach_penalty), (3_000, 70, 15, 300_000, 8_000));
        assert_eq!((r.nature.from_wave, r.nature.min_tier, r.nature.slow), (5, 1, 150));
        assert_eq!(c.waves.len(), 10);
        assert_eq!(c.waves[9].hp_scale, 2_400);
        // About 12 minutes: build time and nine timed waves, then the boss wave until it's done.
        let minutes = f64::from(c.scheduled_ticks()) / f64::from(TICK_HZ) / 60.0;
        assert!((10.0..11.5).contains(&minutes), "{minutes}");
    }

    #[test]
    fn content_errors_are_structured() {
        use ErrorCode::*;
        let cases: [(&str, &str, &str, &str, ErrorCode); 22] = [
            ("stones.json", "\"range_m\": 7.0", "\"rnage_m\": 7.0", "stones[0].tiers[0].rnage_m", UnknownField),
            ("stones.json", "\"glyph\": \"P\"", "\"glyph\": \"W\"", "stones[1].glyph", Duplicate),
            ("stones.json", "\"glyph\": \"P\"", "\"glyph\": \"#\"", "stones[1].glyph", Invalid),
            ("stones.json", "\"splash_m\": 1.8", "\"splash_m\": 0", "stones[2].tiers[0].splash_m", Invalid),
            ("stones.json", "\"policy\": \"first\"", "\"policy\": \"fastest\"", "stones[0].policy", BadChoice),
            ("stones.json", "\"range_m\": 7.0", "\"range_m\": \"far\"", "stones[0].tiers[0].range_m", BadType),
            ("stones.json", "\"range_m\": 7.0, ", "", "stones[0].tiers[0].range_m", Missing),
            ("enemies.json", "\"hp\": 55", "\"hp\": -1", "enemies[0].hp", OutOfRange),
            // Bounds that keep milli-HP in i32 even at the largest wave scale (100 000 HP x 20).
            ("enemies.json", "\"hp\": 55", "\"hp\": 100001", "enemies[0].hp", OutOfRange),
            ("enemies.json", "\"dust\": [3, 5]", "\"dust\": [3, 10001]", "enemies[0].dust", OutOfRange),
            ("enemies.json", "\"dust\": [3, 5]", "\"dust\": [3]", "enemies[0].dust", BadType),
            ("enemies.json", "\"enemy\": \"shambler\", \"every_s\"", "\"enemy\": \"ghoul\", \"every_s\"", "enemies[3].summon.enemy", UnknownRef),
            // Ground enemies must be able to break walls, or a full block stalls the game.
            ("enemies.json", ", \"wall_dps\": 12", "", "enemies[0].wall_dps", Missing),
            ("enemies.json", "\"wall_dps\": 12", "\"wall_dps\": 0", "enemies[0].wall_dps", OutOfRange),
            ("enemies.json", "\"tombstones\": 1
", "\"tombstones\": 1, \"wall_dps\": 5
", "enemies[2].wall_dps", Invalid),
            // A walker summoned onto a cliff could never move.
            (
                "enemies.json",
                "\"movement\": \"walker\",
      \"dust\": [150, 150], \"tombstones\": 5, \"wall_dps\": 150,
      \"summon\": { \"enemy\": \"shambler\"",
                "\"movement\": \"climber\",
      \"dust\": [150, 150], \"tombstones\": 5, \"wall_dps\": 150,
      \"summon\": { \"enemy\": \"runner\"",
                "enemies[3].summon.enemy",
                Invalid,
            ),
            ("waves.json", "\"enemy\": \"runner\", \"count\": 6, \"from\": \"gorges\"", "\"enemy\": \"runner\", \"count\": 6, \"from\": \"cliffs\"", "waves[1].groups[1].from", Invalid),
            ("waves.json", "\"enemy\": \"wraith\", \"count\": 4, \"from\": \"air\"", "\"enemy\": \"wraith\", \"count\": 4, \"from\": \"gorges\"", "waves[3].groups[1].from", Invalid),
            ("waves.json", "\"from\": \"gorge_mid\"", "\"from\": \"gorge_nowhere\"", "waves[9].groups[0].from", UnknownRef),
            ("waves.json", "\"enemy\": \"colossus\"", "\"enemy\": \"dragon\"", "waves[9].groups[0].enemy", UnknownRef),
            ("waves.json", "\"hp\": 2.4", "\"hp\": 21", "waves[9].hp", OutOfRange),
            ("waves.json", "\"tombstones\": 10", "\"tombstones\": 10,", "", Syntax),
        ];
        for (file, from, to, field, code) in cases {
            let e = with(file, from, to).err().unwrap_or_else(|| panic!("{from:?} -> {to:?} was accepted"));
            assert_eq!(e.file, file);
            assert_eq!(e.code, code, "{from:?} -> {to:?}: {e}");
            if !field.is_empty() {
                assert_eq!(e.field, field, "{e}");
            }
        }
        // The largest legal enemy at the largest legal wave scale still loads.
        let big = with("enemies.json", "\"hp\": 1250", "\"hp\": 100000").unwrap();
        assert_eq!(big.enemies[3].hp, 100_000_000);
    }

    #[test]
    fn leaping_is_a_capability_and_tiny_chances_are_refused() {
        let c = Content::builtin();
        let runner = c.enemy(c.enemy_kind("runner").unwrap());
        assert!(runner.leaps && runner.jump_chance == 400);
        assert!(!c.enemy(c.enemy_kind("shambler").unwrap()).leaps);
        let zero = with("enemies.json", "\"chance\": 0.4", "\"chance\": 0").unwrap();
        let r = zero.enemy(zero.enemy_kind("runner").unwrap());
        assert!(r.leaps && r.jump_chance == 0, "chance 0 still leaps when a ledge is the only way");
        let e = with("enemies.json", "\"chance\": 0.4", "\"chance\": 0.0004").unwrap_err();
        assert_eq!((e.code, e.field.as_str()), (ErrorCode::OutOfRange, "enemies[1].jump.chance"), "{e}");
    }

    /// A run's leaps term counts a leaper that leaps by chance, and only that: a leaper whose
    /// chance is 0 (it leaps only where a ledge is the only way, which the walk already counts)
    /// adds none; the smallest chance the format takes adds the same as the stock 0.4.
    #[test]
    fn a_runs_leaps_count_only_a_leaper_that_leaps_by_chance() {
        let stock = Content::builtin().run_bound();
        assert!(stock.leaps > 0, "{stock:?}");
        let zero = with("enemies.json", "\"chance\": 0.4", "\"chance\": 0").unwrap().run_bound();
        assert_eq!((zero.leaps, zero.walk), (0, stock.walk), "{zero:?}");
        let least = with("enemies.json", "\"chance\": 0.4", "\"chance\": 0.001").unwrap().run_bound();
        assert_eq!((least.leaps, least.walk), (stock.leaps, stock.walk), "{least:?}");
    }

    /// Review finding: a leaping summoner can reach a ledge-only island; a summon that can't
    /// leap would be born there with no way out. Validation must catch it.
    #[test]
    fn summons_must_be_able_to_leave_every_cell_their_summoner_reaches() {
        let lf = |t: &str| t.replace("\r\n", "\n");
        // Cut the west lane (row 11) off from the ring, so only the ledge from top:4,13 reaches it,
        // and drop the west cliff's spawn so the map itself stays valid.
        let map = lf(SLAB_01_JSON)
            .replacen("\"....j..#GGGG#.######\"", "\"....j#.#GGGG#.######\"", 1)
            .replacen("\"-----------B--------\"", "\"-----------|--------\"", 1)
            .replacen(",\n    \"cliff_west\": \"west:11,5\"", "", 1);
        assert!(!map.contains("cliff_west") && map.contains("....j#.#"));
        let leaping_boss = lf(ENEMIES_JSON).replacen("\"movement\": \"walker\",\n      \"dust\": [150", "\"movement\": \"walker\", \"jump\": { \"chance\": 0 },\n      \"dust\": [150", 1);
        assert_ne!(leaping_boss, lf(ENEMIES_JSON));

        Content::from_texts(&map, STONES_JSON, ENEMIES_JSON, WAVES_JSON).expect("a walking boss never reaches the island");
        let e = Content::from_texts(&map, STONES_JSON, &leaping_boss, WAVES_JSON).unwrap_err();
        assert_eq!((e.file.as_str(), e.field.as_str(), e.code), ("enemies.json", "enemies[3].summon.enemy", ErrorCode::Unreachable), "{e}");
        assert!(e.reason.contains("top:"), "names the cell: {e}");
        // Summons that can leap too are fine.
        let leaping_summons = leaping_boss.replacen("\"enemy\": \"shambler\", \"every_s\"", "\"enemy\": \"runner\", \"every_s\"", 1);
        Content::from_texts(&map, STONES_JSON, &leaping_summons, WAVES_JSON).expect("runners leap back out");
    }

    #[test]
    fn content_hash_ignores_line_endings_but_not_content() {
        let a = Content::builtin();
        let crlf = |t: &str| t.replace("\r\n", "\n").replace('\n', "\r\n");
        let b = Content::from_texts(&crlf(SLAB_01_JSON), &crlf(STONES_JSON), &crlf(ENEMIES_JSON), &crlf(WAVES_JSON)).unwrap();
        assert_eq!(a.hash, b.hash);
        let c = with("waves.json", "\"start_dust\": 150", "\"start_dust\": 151").unwrap();
        assert_ne!(a.hash, c.hash);
    }

    #[test]
    fn map_catalog_and_load_dir_support_map_json_and_theme_without_moving_hash() {
        assert_eq!(MapCatalog::map_ids(), &[MAP_1, MAP_2, MAP_3, MAP_4]);
        assert_eq!(MapCatalog::entries().len(), 4);
        let m1 = MapCatalog::load_builtin("map_1").expect("map_1 registered");
        assert_eq!(m1.hash, Content::builtin().hash);
        assert_eq!(m1.theme.id, "map_1");
        assert!(MapCatalog::load_builtin("no_such_map").is_none());

        let m2 = MapCatalog::load_builtin(MAP_2).expect("map_2 registered");
        assert!(m2.map.has_bottom() && m2.map.faces().len() == 6);
        assert_eq!(m2.theme.id, MAP_2);
        assert!(!m2.rules.elements.roots_burn);
        assert_eq!(m2.stones.len(), 6);
        assert_eq!(m2.enemies.len(), 4);
        assert_eq!(m2.waves.len(), 10);
        assert_eq!(MapCatalog::builtin_layouts(MAP_2).unwrap().len(), 4);

        let m3 = MapCatalog::load_builtin(MAP_3).expect("map_3 registered");
        assert!(m3.map.has_bottom() && m3.map.faces().len() == 6);
        assert_eq!(m3.theme.id, MAP_3);
        assert!(m3.rules.elements.roots_burn);
        assert_eq!(m3.stones.len(), 7);
        assert_eq!(m3.enemies.len(), 5);
        assert_eq!(m3.waves.len(), 10);
        assert_eq!(MapCatalog::builtin_layouts(MAP_3).unwrap().len(), 5);

        // Temporary directory with map.json + theme.json loads cleanly; theme never affects content_hash.
        let dir = std::env::temp_dir().join(format!("sepulcra_load_dir_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("map.json"), SLAB_01_JSON).unwrap();
        std::fs::write(dir.join("stones.json"), STONES_JSON).unwrap();
        std::fs::write(dir.join("enemies.json"), ENEMIES_JSON).unwrap();
        std::fs::write(dir.join("waves.json"), WAVES_JSON).unwrap();
        let loaded_no_theme = Content::load_dir(&dir).expect("map.json accepted");
        assert_eq!(loaded_no_theme.hash, m1.hash);
        assert_eq!(loaded_no_theme.theme.id, "map_1");

        let custom_theme = r##"{
          "id": "custom_test", "name": "Custom", "subtitle": "Test", "story_beat": "", "music_set": "music/map1_set.json",
          "sky": { "top": "#101010", "horizon": "#202020", "void": "#050505", "light_color": "#ffffff", "light_dir": [0, 1, 0], "light_intensity": 1.0 },
          "ambient": { "color": "#202020", "intensity": 1.0 },
          "fill": { "color": "#202020", "intensity": 0.2 },
          "fog": { "color": "#202020", "start_y": -10.0, "end_y": -25.0, "density": 0.05 },
          "grade": { "exposure": 1.0, "saturation": 1.0, "vibrance": 0.0, "bloom": 0.5 },
          "slab": { "top": "#555555", "cliff_a": "#333333", "cliff_b": "#444444", "fissure": "#222222", "bottom": "#333333", "graveyard": "#aaaaaa", "chalk": "#dddddd", "root_normal": "#5a4632", "root_immune": "#3fe0d0", "root_burn": "#ff7a1f", "root_charred": "#1e1c1b", "has_grass": false },
          "wall_recipe": "recipes/wall_segment.json", "tombstone_recipe": "recipes/tombstone.json", "fence_recipe": "recipes/graveyard_fence.json", "props_style": "custom",
          "stones": {}, "creatures": {}
        }"##;
        std::fs::write(dir.join("theme.json"), custom_theme).unwrap();
        let loaded_with_theme = Content::load_dir(&dir).expect("theme.json loaded");
        assert_eq!(loaded_with_theme.hash, m1.hash, "theme.json must never change content_hash");
        assert_eq!(loaded_with_theme.theme.id, "custom_test");
        assert!(!loaded_with_theme.theme.slab.has_grass);

        // Having both map.json and slab_01.json is refused loudly.
        std::fs::write(dir.join("slab_01.json"), SLAB_01_JSON).unwrap();
        let e = Content::load_dir(&dir).unwrap_err();
        assert_eq!((e.file.as_str(), e.code), ("map.json", ErrorCode::Invalid));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn roots_burn_and_ward_roots_hash_isolation() {
        let base = Content::proving();
        // Explicit roots_burn: false and ward_roots: false must leave proving hash identical.
        let stones_false = PROVING_STONES_JSON
            .replace("\"shove_fade\": 0.25,", "\"shove_fade\": 0.25, \"roots_burn\": false,")
            .replace("\"slow_s\": 1.5 }", "\"slow_s\": 1.5, \"ward_roots\": false }");
        let same = Content::from_texts(SLAB_01_JSON, &stones_false, PROVING_ENEMIES_JSON, PROVING_WAVES_JSON).unwrap();
        assert_eq!(same.hash, base.hash, "disabled roots_burn/ward_roots must not change proving hash");

        // Enabling roots_burn or ward_roots changes the content hash.
        let stones_burn = PROVING_STONES_JSON.replace("\"shove_fade\": 0.25,", "\"shove_fade\": 0.25, \"roots_burn\": true, \"root_burn_s\": 6.0, \"root_regrow_s\": 15.0,");
        let burn = Content::from_texts(SLAB_01_JSON, &stones_burn, PROVING_ENEMIES_JSON, PROVING_WAVES_JSON).unwrap();
        assert_ne!(burn.hash, base.hash);
        assert!(burn.rules.elements.roots_burn);

        let stones_ward = PROVING_STONES_JSON.replacen("\"slow_s\": 1.5 }", "\"slow_s\": 1.5, \"ward_roots\": true }", 1);
        let ward = Content::from_texts(SLAB_01_JSON, &stones_ward, PROVING_ENEMIES_JSON, PROVING_WAVES_JSON).unwrap();
        assert_ne!(ward.hash, base.hash);
    }
}
