//! The simulation: state, commands, events and the fixed tick.
//!
//! [`State::step`] is the whole game: apply the player's commands, then advance one tick. Order
//! within a tick (fixed, documented because replays depend on it):
//!
//! 1. Commands, in the order given ([`State::apply`]).
//! 2. The wave timer: start the next wave when it runs out.
//! 3. Spawns that are due, then boss summons.
//! 4. Enemies move, by id: ground enemies follow the flow field (or break walls when no route is
//!    open), runners roll for lane jumps, flyers circle and dive; arrivals at the graveyard cost
//!    tombstones.
//! 5. Stones fire, by cell id.
//! 6. Projectiles fly and hit, by id.
//! 7. The elements (content that has them only: the proving ground): bursts queued by the
//!    exploding dead, after each of steps 4 to 6 and then burning, chill, thaws, fuses, rubble and
//!    the slab's fire (`sim_elements.rs`, `blaze.rs`).
//! 8. The dead are removed; wave-cleared, won and lost are decided.
//!
//! Everything in [`State`] is integers, ordered containers and seeded RNG streams, so the same
//! seed and the same commands give the same [`State::hash`] on every machine.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Unbounded};
use std::fmt;
use std::sync::Arc;

use specula_core::hash::StableHasher;
use specula_core::rng::Rng;

use crate::blaze::Blaze;
use crate::content::{Attack, Content, EnemyDef, EnemyKind, Policy, SpawnPoint, StoneDef, StoneKind, Tier};
use crate::fixed::{Pos, TICK_HZ};
use crate::map::{Cell, CellId, CellKind, Face};
use crate::path::{Class, Fields, Route, UNREACHABLE};

#[path = "sim_save.rs"]
mod save;
#[path = "sim_elements.rs"]
mod elements;
use elements::cell_in_range;
pub use elements::{EnemyEl, RootFire};
pub use save::{StateError, STATE_VERSION};

pub type EnemyId = u32;
pub type ProjectileId = u32;

/// Height of a stone's muzzle above its cell, where projectiles start.
const MUZZLE: i32 = 1500;

/// Muzzle position for a stone standing on `c`: `+MUZZLE` along `+Y` on Top/Cliffs, and
/// `-MUZZLE` along `-Y` on the underside (`Face::Bottom`) so projectiles spawn outside the cube.
pub(crate) fn muzzle(c: &Cell) -> Pos {
    if c.face.is_bottom() { c.pos.up(-MUZZLE) } else { c.pos.up(MUZZLE) }
}

/// Visual and gameplay state of nature roots on a cell, for presentation (`sepulcra-app`) and tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RootVisual {
    /// No roots on this cell.
    None,
    /// Normal Wave-5 roots (15% slow active).
    Normal,
    /// Fire-immunized by a nearby `ward_roots` stone (`Sylva`): 15% slow active, cannot burn.
    Immune,
    /// Catching fire: 15% slow lost, ignites ground enemies within `elements.cell_reach_m`.
    Burning,
    /// Burnt to soot: 15% slow lost until it regrows.
    Charred,
}

/// How long an enemy may stand with no route at all before it is removed ([`Event::Stranded`]).
pub const STRANDED_TICKS: u32 = 5 * TICK_HZ;

/// Player input. Commands address cells (one stone per cell), so agents, replays and the UI all
/// speak the same language. Recorded with their tick, they replay a run exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    PlaceStone { cell: CellId, stone: StoneKind },
    /// Carve the next tier of runes into the stone on `cell`.
    Upgrade { cell: CellId },
    /// Refunds 70 % of everything spent on the stone.
    Sell { cell: CellId },
    PlaceWall { cell: CellId },
    /// Refunds 70 % of the wall's cost, scaled by its remaining HP.
    RemoveWall { cell: CellId },
    /// Start the next wave now, for bonus dust.
    CallWave,
}

/// Why a command was refused. Rejected commands change nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rejection {
    GameOver,
    UnknownCell,
    UnknownStone,
    /// Stones go on fragment and ledge cells only.
    NotBuildable,
    /// A prop that blocks building (`blocks_build`, map data) covers the cell: its index in
    /// [`crate::Map::props`].
    PropBlocks { prop: u16 },
    Occupied,
    NoStone,
    MaxTier,
    NotEnoughDust { need: i32, have: i32 },
    /// Walls go on top-face lane cells only.
    NotWallable,
    WallExists,
    NoWall,
    /// A ground enemy stands on or is stepping into the cell.
    EnemyInTheWay { enemy: EnemyId },
    NoMoreWaves,
}

impl Rejection {
    /// A stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Rejection::GameOver => "game_over",
            Rejection::UnknownCell => "unknown_cell",
            Rejection::UnknownStone => "unknown_stone",
            Rejection::NotBuildable => "not_buildable",
            Rejection::PropBlocks { .. } => "prop_blocks",
            Rejection::Occupied => "occupied",
            Rejection::NoStone => "no_stone",
            Rejection::MaxTier => "max_tier",
            Rejection::NotEnoughDust { .. } => "not_enough_dust",
            Rejection::NotWallable => "not_wallable",
            Rejection::WallExists => "wall_exists",
            Rejection::NoWall => "no_wall",
            Rejection::EnemyInTheWay { .. } => "enemy_in_the_way",
            Rejection::NoMoreWaves => "no_more_waves",
        }
    }
}

impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Rejection::NotEnoughDust { need, have } => write!(f, "not_enough_dust (need {need}, have {have})"),
            Rejection::EnemyInTheWay { enemy } => write!(f, "enemy_in_the_way (enemy {enemy})"),
            Rejection::PropBlocks { prop } => write!(f, "prop_blocks (prop {prop})"),
            r => f.write_str(r.code()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Outcome {
    Running,
    Won,
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DustSource {
    Kill,
    Income,
    EarlyCall,
    Refund,
}

/// What happened during a step, for presentation, audio and tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    WaveStarted { wave: u16, early: bool },
    WaveCleared { wave: u16 },
    Spawned { enemy: EnemyId, kind: EnemyKind, pos: Pos },
    /// A runner leapt a cracked ledge to the neighbouring lane.
    Jumped { enemy: EnemyId, from: CellId, to: CellId },
    /// An enemy with no open route started breaking a wall.
    AttackingWall { enemy: EnemyId, wall: CellId },
    Shot { stone: CellId, projectile: ProjectileId, target: EnemyId },
    /// A pulse stone fired at every eligible enemy in range.
    Pulsed { stone: CellId, affected: u16 },
    Hit { projectile: ProjectileId, enemy: EnemyId, damage: i32 },
    /// A splash projectile landed.
    Exploded { projectile: ProjectileId, pos: Pos },
    /// A bolt arrived after its target had died.
    Missed { projectile: ProjectileId },
    Died { enemy: EnemyId, kind: EnemyKind, pos: Pos },
    DustGained { amount: i32, source: DustSource },
    DustSpent { amount: i32 },
    StonePlaced { cell: CellId, stone: StoneKind },
    StoneUpgraded { cell: CellId, tier: u8 },
    StoneSold { cell: CellId, refund: i32 },
    WallPlaced { cell: CellId },
    WallRemoved { cell: CellId, refund: i32 },
    /// Emitted when a wall's HP crosses 75 %, 50 % or 25 %.
    WallDamaged { cell: CellId, hp: i32, max_hp: i32 },
    WallBroken { cell: CellId },
    TombstonesLost { enemy: EnemyId, kind: EnemyKind, lost: i32, remaining: i32 },
    /// An enemy with no route at all, even through walls, for [`STRANDED_TICKS`] was removed
    /// (no dust, no tombstone), so it can't hold its wave open forever. Content validation rules
    /// this out (every spawn reaches the graveyard for whoever spawns there, and every cell a
    /// summoner can stand on does for its summons), so this is only a safety net.
    Stranded { enemy: EnemyId, kind: EnemyKind, pos: Pos },
    Won,
    Lost,
    /// Command `index` of this step was refused.
    Rejected { index: u16, reason: Rejection },
    // ---- the elements (proving ground; never on the shipped maps) ----
    /// Lightning hit `enemy`, from `from` (the stone's muzzle or the last enemy of the chain);
    /// `link` 0 is the first hit, 1.. the jumps.
    Struck { stone: CellId, enemy: EnemyId, from: Pos, damage: i32, link: u8 },
    /// A gust shoved `affected` enemies back along their paths; the stone recharges now.
    /// `dir` is the wind's horizontal direction (permille), from the stone to its target.
    Gusted { stone: CellId, affected: u16, dir: (i32, i32) },
    /// Stone spikes erupted along `cells` lane cells from `at`.
    Heaved { stone: CellId, at: CellId, cells: u8, affected: u16 },
    Ignited { enemy: EnemyId },
    /// Its fire went out before it burnt down (frost, earth).
    Extinguished { enemy: EnemyId },
    Frozen { enemy: EnemyId },
    /// It thawed: by time, or by fire (`steam`). It is wet now.
    Thawed { enemy: EnemyId, steam: bool },
    /// A hit on a frozen enemy shattered the ice, with its bonus damage.
    Shattered { enemy: EnemyId, damage: i32 },
    /// An exploding enemy burst at `pos`, destroying `walls` walls and hitting `hit` enemies.
    Detonated { enemy: EnemyId, pos: Pos, walls: u16, hit: u16 },
    /// An earth stone raised rubble on a lane cell: a wall that crumbles.
    RubbleRaised { cell: CellId },
    /// Rubble crumbled by itself.
    WallCrumbled { cell: CellId },
    /// `enemy`'s wave has passed its hour ([`crate::content::WAVE_HOUR_TICKS`] after its last
    /// entry) with it still standing: from this tick it is in **furor**, and nothing holds it
    /// (DESIGN.md, "Furor"). Never on a stock run.
    Furor { enemy: EnemyId },
    /// A fuel cell caught fire, burnt out, or was put out.
    CellCaught { cell: CellId },
    CellSpent { cell: CellId },
    CellSmothered { cell: CellId },
    /// A Wave-5 nature root caught fire (only when `elements.roots_burn` is enabled).
    RootIgnited(CellId),
    /// A burning root went out (extinguished by `Sylva` ward, frost/earth cover, burn expiry to
    /// char, or the rooting stone being sold).
    RootExtinguished(CellId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stone {
    pub kind: StoneKind,
    /// 0 = tier I.
    pub tier: u8,
    /// Dust spent on it so far (selling refunds a share).
    pub invested: i32,
    pub ready_at: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Wall {
    pub hp: i32,
    pub max_hp: i32,
    pub cost: i32,
}

/// Rubble standing on a lane cell (DESIGN.md, "Saxum"): temporary, by its own rules. It goes
/// when the dead have broken it (`hp` of `max_hp`, milli-HP: its wall's) or when its life ends
/// (it rose at `raised` and crumbles at `until`), whichever comes first; a heave never restores
/// either.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RubbleStand {
    pub cell: CellId,
    pub hp: i32,
    pub max_hp: i32,
    pub raised: u32,
    pub until: u32,
}

impl RubbleStand {
    /// The life it was raised with, ticks (beside `max_hp`, its full health).
    pub fn life(&self) -> u32 {
        self.until.saturating_sub(self.raised)
    }

    /// The life it has left at `tick`, ticks (beside `hp`, the health it has left).
    pub fn life_left(&self, tick: u32) -> u32 {
        self.until.saturating_sub(tick)
    }

    /// What its health bar shows at `tick`, permille: the lesser of the health it has left and the
    /// life it has left, since either ending first ends it. 0 when it is gone.
    pub fn left_permille(&self, tick: u32) -> i32 {
        let health = i64::from(self.hp.max(0)) * 1000 / i64::from(self.max_hp.max(1));
        let life = i64::from(self.life_left(tick)) * 1000 / i64::from(self.life().max(1));
        health.min(life).clamp(0, 1000) as i32
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Motion {
    /// Walking (or leaping, when `leap`) the edge `from → to`; `progress` of `len` mm.
    /// Standing still (spawning, attacking a wall) is `from == to` with `len == 0`.
    Ground { from: CellId, to: CellId, progress: i32, len: i32, leap: bool },
    /// Flying `from → to`. Circling the ring while `hops_left > 0` (`ring` is the index of `to`),
    /// then one dive at the graveyard.
    Air { from: Pos, to: Pos, progress: i32, len: i32, ring: u16, dir: i8, hops_left: u16, diving: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Enemy {
    pub id: EnemyId,
    pub kind: EnemyKind,
    pub wave: u16,
    /// Milli-HP.
    pub hp: i32,
    pub max_hp: i32,
    pub pos: Pos,
    pub motion: Motion,
    /// Current slow (permille) while `tick < slow_until`.
    pub slow: i32,
    pub slow_until: u32,
    /// The wall it is breaking this tick.
    pub attacking: Option<CellId>,
    /// Distance left to the graveyard, in mm (what "first" targeting sorts by).
    pub remaining: i32,
    pub alive: bool,
    carry: i64,
    next_summon: u32,
    /// Ticks spent with no route at all.
    stuck: u32,
    /// What the elements did to it (all zero on the shipped maps).
    pub el: EnemyEl,
}

impl Enemy {
    /// The cell it is nearer to (ground enemies only).
    pub fn cell(&self) -> Option<CellId> {
        match self.motion {
            Motion::Ground { from, to, progress, len, .. } => Some(if progress * 2 < len { from } else { to }),
            Motion::Air { .. } => None,
        }
    }

    /// The face it is on; `None` in the air.
    pub fn face(&self, content: &Content) -> Option<Face> {
        self.cell().map(|c| content.map.cell(c).face)
    }

    pub fn is_slowed(&self, tick: u32) -> bool {
        tick < self.slow_until
    }

    /// Metres, for presentation.
    pub fn world_pos_f32(&self) -> [f32; 3] {
        self.pos.to_f32()
    }

    fn touches(&self, cell: CellId) -> bool {
        matches!(self.motion, Motion::Ground { from, to, .. } if from == cell || to == cell)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Projectile {
    pub id: ProjectileId,
    pub stone: StoneKind,
    pub tier: u8,
    pub origin: Pos,
    pub pos: Pos,
    /// Where it is heading: the target's position (bolts follow it) or the landing point (lobs).
    pub aim: Pos,
    pub target: Option<EnemyId>,
    pub homing: bool,
    /// Damage aura bonus (permille) snapshotted at fire time (0 on Maps 1–3).
    pub aura_boost: i32,
    done: bool,
}

impl Projectile {
    pub fn world_pos_f32(&self) -> [f32; 3] {
        self.pos.to_f32()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct WaveStats {
    pub started_at: Option<u32>,
    pub cleared_at: Option<u32>,
    pub spawned: u32,
    pub killed: u32,
    pub leaked: u32,
    pub tombstones_lost: i32,
    /// Removed after [`STRANDED_TICKS`] with no route (never on validated content).
    pub stranded: u32,
    pub dust_from_kills: i32,
    /// Enemies of this wave not yet spawned.
    pub pending: u32,
    /// Enemies of this wave on the slab now.
    pub alive: u32,
    /// Bursts of this wave's exploding enemies that went off: on a wall (no dust, no tombstone)
    /// or where one was killed (also counted in `killed`). Counted as each goes off, never after a
    /// loss (elements only).
    pub detonated: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum SpawnAt {
    Ground(CellId),
    Air { entry: u16, dir: i8, hops: u16 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Pending {
    tick: u32,
    seq: u32,
    enemy: EnemyKind,
    wave: u16,
    at: SpawnAt,
}

/// The whole game state: the shared, immutable [`Content`] plus the world that changes.
/// Cheap to clone (content is shared), so "what if" previews and rollbacks are just clones.
#[derive(Clone, Debug)]
pub struct State {
    content: Arc<Content>,
    w: World,
}

/// Everything that changes during a run. Split from [`State`] so the tick can borrow the
/// content and the world separately: no `Arc` is touched per tick (a tick costs well under a
/// microsecond, so in parallel sweeps even one contended reference-count update per tick
/// doubled the run time).
#[derive(Clone, Debug)]
struct World {
    seed: u64,
    tick: u32,
    wave: u16,
    next_wave_tick: Option<u32>,
    dust: i32,
    tombstones: i32,
    outcome: Outcome,
    rng_waves: Rng,
    rng_jump: Rng,
    rng_drops: Rng,
    next_enemy: u32,
    next_projectile: u32,
    next_seq: u32,
    pending: Vec<Pending>,
    enemies: Vec<Enemy>,
    stones: BTreeMap<CellId, Stone>,
    walls: BTreeMap<CellId, Wall>,
    projectiles: Vec<Projectile>,
    wave_stats: Vec<WaveStats>,
    /// The slab's fire (empty without fuel).
    blaze: Blaze,
    /// Rubble an earth stone raised: its wall's cell, the tick it rose and the tick it crumbles
    /// (its health is its wall's).
    rubble: BTreeMap<CellId, (u32, u32)>,
    /// Cells whose rubble has gone (broken, blasted, crumbled or taken down), each with the
    /// [`World::next_enemy`] of the tick it went: while any living enemy's id is below it, no
    /// rubble rises on that cell again (DESIGN.md, "Saxum": rubble is temporary).
    spent: BTreeMap<CellId, EnemyId>,
    /// Burning or charred Wave-5 nature roots (only populated when `elements.roots_burn` is true).
    root_fire: BTreeMap<CellId, RootFire>,
    /// Exploding enemies to burst before this tick ends (always empty between ticks).
    bursts: Vec<EnemyId>,
    // Derived from the state above (so not hashed), refreshed eagerly when it changes.
    blocked: Vec<bool>,
    fields: Fields,
    rooted: Vec<bool>,
    /// Rooted cells protected against fire by a placed `ward_roots` stone (`Sylva`).
    root_immune: Vec<bool>,
    /// Tests only: furor switched off, so a test can hold what another rule holds by itself.
    #[cfg(test)]
    no_furor: bool,
}

/// `step(&mut state, &commands)`: the pure-function form of [`State::step`].
pub fn step(state: &mut State, commands: &[Command]) -> Vec<Event> {
    state.step(commands)
}

impl State {
    pub fn new(content: Arc<Content>, seed: u64) -> State {
        let n = content.map.cells().len();
        let blocked = vec![false; n];
        let fields = Fields::build(&content.map, &blocked, content.rules.wall.breach_penalty);
        let w = World {
            seed,
            tick: 0,
            wave: 0,
            next_wave_tick: Some(content.rules.build_ticks),
            dust: content.rules.start_dust,
            tombstones: content.rules.tombstones,
            outcome: Outcome::Running,
            rng_waves: Rng::named(seed, "waves"),
            rng_jump: Rng::named(seed, "lane_jump"),
            rng_drops: Rng::named(seed, "drops"),
            next_enemy: 1,
            next_projectile: 1,
            next_seq: 0,
            pending: Vec::new(),
            enemies: Vec::new(),
            stones: BTreeMap::new(),
            walls: BTreeMap::new(),
            projectiles: Vec::new(),
            wave_stats: vec![WaveStats::default(); content.waves.len()],
            blaze: Blaze::new(&content),
            rubble: BTreeMap::new(),
            spent: BTreeMap::new(),
            root_fire: BTreeMap::new(),
            bursts: Vec::new(),
            blocked,
            fields,
            rooted: vec![false; n],
            root_immune: vec![false; n],
            #[cfg(test)]
            no_furor: false,
        };
        State { content, w }
    }

    /// The slab's fire (its fuel cells in [`Content::fuel`]'s order, and the gusts' winds).
    pub fn blaze(&self) -> &Blaze {
        &self.w.blaze
    }

    /// Rubble standing, in cell order, with what its bar shows ([`RubbleStand`]).
    pub fn rubble(&self) -> impl Iterator<Item = RubbleStand> + '_ {
        self.w.rubble.iter().map(|(&cell, &(raised, until))| {
            let w = self.w.walls.get(&cell).copied().unwrap_or(Wall { hp: 0, max_hp: 1, cost: 0 });
            RubbleStand { cell, hp: w.hp, max_hp: w.max_hp, raised, until }
        })
    }

    /// How charged the stone on `cell` is, permille (1000: ready). A wind stone's gust spends
    /// it all, and it fills again over its cooldown: what the player sees filling.
    pub fn charge(&self, cell: CellId) -> Option<i32> {
        let s = self.w.stones.get(&cell)?;
        let cd = i64::from(self.content.stone(s.kind).tiers[usize::from(s.tier)].cooldown.max(1));
        let left = i64::from(s.ready_at.saturating_sub(self.w.tick)).min(cd);
        Some((1000 - left * 1000 / cd) as i32)
    }

    // ---- read access (presentation, agents, tests) ----

    pub fn content(&self) -> &Content {
        &self.content
    }

    pub fn content_arc(&self) -> &Arc<Content> {
        &self.content
    }

    pub fn seed(&self) -> u64 {
        self.w.seed
    }

    pub fn tick(&self) -> u32 {
        self.w.tick
    }

    /// Waves started so far (1-based number of the current wave; 0 before the first).
    pub fn wave(&self) -> u16 {
        self.w.wave
    }

    pub fn waves_total(&self) -> u16 {
        self.content.waves.len() as u16
    }

    /// When the next wave starts on its own (`None` after the last has started).
    pub fn next_wave_tick(&self) -> Option<u32> {
        self.w.next_wave_tick
    }

    pub fn dust(&self) -> i32 {
        self.w.dust
    }

    pub fn tombstones(&self) -> i32 {
        self.w.tombstones
    }

    pub fn outcome(&self) -> Outcome {
        self.w.outcome
    }

    /// Living enemies, sorted by id.
    pub fn enemies(&self) -> &[Enemy] {
        &self.w.enemies
    }

    pub fn enemy(&self, id: EnemyId) -> Option<&Enemy> {
        self.w.enemy_index(id).map(|i| &self.w.enemies[i])
    }

    pub fn stones(&self) -> impl Iterator<Item = (CellId, &Stone)> {
        self.w.stones.iter().map(|(c, s)| (*c, s))
    }

    pub fn stone(&self, cell: CellId) -> Option<&Stone> {
        self.w.stones.get(&cell)
    }

    pub fn walls(&self) -> impl Iterator<Item = (CellId, &Wall)> {
        self.w.walls.iter().map(|(c, w)| (*c, w))
    }

    pub fn wall(&self, cell: CellId) -> Option<&Wall> {
        self.w.walls.get(&cell)
    }

    pub fn projectiles(&self) -> &[Projectile] {
        &self.w.projectiles
    }

    /// Per wave (index 0 = wave 1).
    pub fn wave_stats(&self) -> &[WaveStats] {
        &self.w.wave_stats
    }

    /// Lane cells slowed by roots (nature, from the wave in `stones.json`).
    pub fn is_rooted(&self, cell: CellId) -> bool {
        self.w.rooted[cell.index()]
    }

    /// True when `cell` has nature roots protected against fire by a placed `ward_roots` stone.
    pub fn is_root_immune(&self, cell: CellId) -> bool {
        self.w.rooted[cell.index()] && self.w.root_immune[cell.index()]
    }

    /// Current visual/gameplay state of nature roots on `cell`.
    pub fn root_visual(&self, cell: CellId) -> RootVisual {
        if !self.w.rooted[cell.index()] {
            return RootVisual::None;
        }
        match self.w.root_fire.get(&cell).copied() {
            Some(RootFire::Burning { .. }) => RootVisual::Burning,
            Some(RootFire::Charred { .. }) => RootVisual::Charred,
            None if self.w.root_immune[cell.index()] => RootVisual::Immune,
            None => RootVisual::Normal,
        }
    }

    /// The current flow fields (for debug overlays and tests).
    pub fn fields(&self) -> &Fields {
        &self.w.fields
    }

    /// Enemies scheduled but not yet spawned.
    pub fn pending_spawns(&self) -> usize {
        self.w.pending.len()
    }

    /// Would `cmd` be accepted right now? Changes nothing (for UI previews).
    pub fn check(&self, cmd: &Command) -> Result<(), Rejection> {
        self.w.check(&self.content, cmd)
    }

    /// Applies one command now, without advancing time (building during active pause).
    /// Applying at tick T and then stepping is identical to `step` at tick T with the command.
    pub fn apply(&mut self, cmd: &Command, ev: &mut Vec<Event>) -> Result<(), Rejection> {
        self.w.apply(&self.content, cmd, ev)
    }

    /// Applies `commands` (refused ones become [`Event::Rejected`]), then advances one tick.
    /// After the game is won or lost, time stops and every command is refused.
    pub fn step(&mut self, commands: &[Command]) -> Vec<Event> {
        let mut ev = Vec::new();
        self.w.step(&self.content, commands, &mut ev);
        ev
    }

    /// [`State::step`] appending to a caller-owned buffer, so a long run allocates no event
    /// vector per tick (clear it between ticks if you only want this tick's events).
    pub fn step_into(&mut self, commands: &[Command], events: &mut Vec<Event>) {
        self.w.step(&self.content, commands, events);
    }

    /// A 64-bit hash of the entire simulation state (content included), in a fixed order.
    /// Same seed + same commands → same hash every tick, on every machine.
    pub fn hash(&self) -> u64 {
        self.w.hash(&self.content)
    }

    /// The map with stones (their glyph), walls (`=`) and ground enemies (their glyph, or a
    /// count when several share a cell) drawn in, under a one-line status header.
    pub fn ascii(&self) -> String {
        self.w.ascii(&self.content)
    }
}

impl World {
    // ---- commands ----

    /// Would `cmd` be accepted right now? Changes nothing (for UI previews).
    fn check(&self, content: &Content, cmd: &Command) -> Result<(), Rejection> {
        if self.outcome != Outcome::Running {
            return Err(Rejection::GameOver);
        }
        let map = &content.map;
        let cell_of = |c: CellId| if c.index() < map.cells().len() { Ok(map.cell(c)) } else { Err(Rejection::UnknownCell) };
        match *cmd {
            Command::PlaceStone { cell, stone } => {
                let c = cell_of(cell)?;
                let def = content.stones.get(usize::from(stone.0)).ok_or(Rejection::UnknownStone)?;
                if !c.kind.buildable() {
                    return Err(Rejection::NotBuildable);
                }
                if let Some(prop) = map.blocking_prop(cell) {
                    return Err(Rejection::PropBlocks { prop });
                }
                if self.stones.contains_key(&cell) {
                    return Err(Rejection::Occupied);
                }
                self.afford(def.tiers[0].cost)
            }
            Command::Upgrade { cell } => {
                cell_of(cell)?;
                let s = self.stones.get(&cell).ok_or(Rejection::NoStone)?;
                let tiers = &content.stone(s.kind).tiers;
                let next = tiers.get(usize::from(s.tier) + 1).ok_or(Rejection::MaxTier)?;
                self.afford(next.cost)
            }
            Command::Sell { cell } => {
                cell_of(cell)?;
                self.stones.get(&cell).map(|_| ()).ok_or(Rejection::NoStone)
            }
            Command::PlaceWall { cell } => {
                let c = cell_of(cell)?;
                if !c.kind.wallable() {
                    return Err(Rejection::NotWallable);
                }
                if self.walls.contains_key(&cell) {
                    return Err(Rejection::WallExists);
                }
                if let Some(e) = self.enemies.iter().find(|e| e.alive && e.touches(cell)) {
                    return Err(Rejection::EnemyInTheWay { enemy: e.id });
                }
                self.afford(content.rules.wall.cost)
            }
            Command::RemoveWall { cell } => {
                cell_of(cell)?;
                self.walls.get(&cell).map(|_| ()).ok_or(Rejection::NoWall)
            }
            Command::CallWave => {
                if usize::from(self.wave) >= content.waves.len() {
                    return Err(Rejection::NoMoreWaves);
                }
                Ok(())
            }
        }
    }

    fn afford(&self, cost: i32) -> Result<(), Rejection> {
        if cost > self.dust {
            Err(Rejection::NotEnoughDust { need: cost, have: self.dust })
        } else {
            Ok(())
        }
    }

    /// Applies one command now, without advancing time (building during active pause).
    /// Applying at tick T and then stepping is identical to `step` at tick T with the command.
    fn apply(&mut self, content: &Content, cmd: &Command, ev: &mut Vec<Event>) -> Result<(), Rejection> {
        self.check(content, cmd)?;
        let rules = &content.rules;
        match *cmd {
            Command::PlaceStone { cell, stone } => {
                let cost = content.stone(stone).tiers[0].cost;
                self.spend(cost, ev);
                self.stones.insert(cell, Stone { kind: stone, tier: 0, invested: cost, ready_at: self.tick });
                ev.push(Event::StonePlaced { cell, stone });
                self.refresh_roots(content, ev);
            }
            Command::Upgrade { cell } => {
                let s = self.stones[&cell];
                let cost = content.stone(s.kind).tiers[usize::from(s.tier) + 1].cost;
                self.spend(cost, ev);
                let s = self.stones.get_mut(&cell).expect("checked");
                s.tier += 1;
                s.invested += cost;
                ev.push(Event::StoneUpgraded { cell, tier: s.tier });
                self.refresh_roots(content, ev);
            }
            Command::Sell { cell } => {
                let s = self.stones.remove(&cell).expect("checked");
                let refund = s.invested * rules.refund_percent / 100;
                self.gain(refund, DustSource::Refund, ev);
                ev.push(Event::StoneSold { cell, refund });
                self.refresh_roots(content, ev);
            }
            Command::PlaceWall { cell } => {
                self.spend(rules.wall.cost, ev);
                self.walls.insert(cell, Wall { hp: rules.wall.hp, max_hp: rules.wall.hp, cost: rules.wall.cost });
                ev.push(Event::WallPlaced { cell });
                self.set_blocked(content, cell, true);
            }
            Command::RemoveWall { cell } => {
                let w = self.walls.remove(&cell).expect("checked");
                self.rubble_gone(cell);
                let refund = (i64::from(w.cost) * i64::from(rules.refund_percent) * i64::from(w.hp.max(0))
                    / (100 * i64::from(w.max_hp.max(1)))) as i32;
                self.gain(refund, DustSource::Refund, ev);
                ev.push(Event::WallRemoved { cell, refund });
                self.set_blocked(content, cell, false);
            }
            Command::CallWave => self.start_wave(content, true, ev),
        }
        Ok(())
    }

    fn spend(&mut self, amount: i32, ev: &mut Vec<Event>) {
        self.dust -= amount;
        if amount > 0 {
            ev.push(Event::DustSpent { amount });
        }
    }

    fn gain(&mut self, amount: i32, source: DustSource, ev: &mut Vec<Event>) {
        if amount > 0 {
            self.dust = self.dust.saturating_add(amount);
            ev.push(Event::DustGained { amount, source });
        }
    }

    fn set_blocked(&mut self, content: &Content, cell: CellId, on: bool) {
        self.blocked[cell.index()] = on;
        self.fields = Fields::build(&content.map, &self.blocked, content.rules.wall.breach_penalty);
    }

    /// Recomputes derived `rooted` and `root_immune` masks from placed stones and current wave
    /// without mutating `root_fire` or emitting events (used on load).
    fn refresh_roots_derived(&mut self, content: &Content) {
        let nat = content.rules.nature;
        self.rooted.iter_mut().for_each(|r| *r = false);
        self.root_immune.iter_mut().for_each(|r| *r = false);
        if self.wave < nat.from_wave || nat.slow == 0 {
            return;
        }
        let r2 = i64::from(nat.radius) * i64::from(nat.radius);
        for (cell, s) in &self.stones {
            if s.tier < nat.min_tier {
                continue;
            }
            let c = content.map.cell(*cell);
            for other in content.map.cells() {
                if other.face == c.face && other.kind.walkable(true) && other.pos.dist2(c.pos) <= r2 {
                    self.rooted[other.id.index()] = true;
                }
            }
        }
        for (cell, s) in &self.stones {
            let tier = &content.stone(s.kind).tiers[usize::from(s.tier)];
            if !tier.el.ward_roots {
                continue;
            }
            let c = content.map.cell(*cell);
            for other in content.map.cells() {
                if self.rooted[other.id.index()] && cell_in_range(content, c, tier.range, other) {
                    self.root_immune[other.id.index()] = true;
                }
            }
        }
    }

    fn refresh_roots(&mut self, content: &Content, ev: &mut Vec<Event>) {
        self.refresh_roots_derived(content);
        if self.root_fire.is_empty() {
            return;
        }
        // Clear any root fire on cells that lost their roots, and immediately extinguish burning
        // roots that just came under a `ward_roots` stone's protection.
        let mut drop_cells = Vec::new();
        for (&cell, &rf) in &self.root_fire {
            let idx = cell.index();
            if !self.rooted[idx] {
                drop_cells.push((cell, matches!(rf, RootFire::Burning { .. })));
            } else if self.root_immune[idx] && matches!(rf, RootFire::Burning { .. }) {
                drop_cells.push((cell, true));
            }
        }
        for (cell, was_burning) in drop_cells {
            self.root_fire.remove(&cell);
            if was_burning {
                ev.push(Event::RootExtinguished(cell));
            }
        }
    }

    fn root_slows(&self, cell: CellId) -> bool {
        self.rooted[cell.index()] && !self.root_fire.contains_key(&cell)
    }

    // ---- the tick ----

    /// Applies `commands` (refused ones become [`Event::Rejected`]), then advances one tick.
    /// After the game is won or lost, time stops and every command is refused.
    fn step(&mut self, content: &Content, commands: &[Command], ev: &mut Vec<Event>) {
        for (i, c) in commands.iter().enumerate() {
            if let Err(reason) = self.apply(content, c, ev) {
                ev.push(Event::Rejected { index: i as u16, reason });
            }
        }
        if self.outcome != Outcome::Running {
            return;
        }
        if self.next_wave_tick.is_some_and(|t| self.tick >= t) {
            self.start_wave(content, false, ev);
        }
        self.spawn_due(content, ev);
        self.summon(content, ev);
        self.move_enemies(content, ev);
        let elemental = content.elemental();
        if elemental && self.outcome == Outcome::Running {
            self.run_bursts(content, ev);
        }
        // A burst queued by a move before the dead reached the graveyard does not go off after
        // `Lost` (nothing happens after it this tick); a lost game keeps no queued burst.
        self.bursts.clear();
        if self.outcome == Outcome::Running {
            self.fire_stones(content, ev);
            if elemental {
                self.run_bursts(content, ev);
            }
            self.move_projectiles(content, ev);
            if elemental {
                self.run_bursts(content, ev);
                // 8. The elements: burning, chill, thaw, fuses, rubble, the slab's fire.
                self.elements_tick(content, ev);
                self.run_bursts(content, ev);
            }
        }
        // After a loss nothing else happens this tick: no shots or kills after `Lost`.
        self.finish_tick(ev);
        self.tick += 1;
    }

    fn start_wave(&mut self, content: &Content, early: bool, ev: &mut Vec<Event>) {
        let w = usize::from(self.wave);
        let def = &content.waves[w];
        if early {
            if let Some(t) = self.next_wave_tick {
                let left = i64::from(t.saturating_sub(self.tick));
                let bonus = left * i64::from(content.rules.early_call_milli_per_s) / (i64::from(TICK_HZ) * 1000);
                self.gain(bonus.min(i64::from(i32::MAX)) as i32, DustSource::EarlyCall, ev);
            }
        }
        self.wave += 1;
        ev.push(Event::WaveStarted { wave: self.wave, early });
        self.gain(def.income, DustSource::Income, ev);
        self.wave_stats[w].started_at = Some(self.tick);
        for g in &def.groups {
            let edef = content.enemy(g.enemy);
            for k in 0..u32::from(g.count) {
                let point = g.from[self.rng_waves.below(g.from.len() as u32) as usize];
                let at = match point {
                    SpawnPoint::Ground(i) => SpawnAt::Ground(content.map.spawns[usize::from(i)].cell),
                    SpawnPoint::Air(entry) => {
                        let dir = if self.rng_waves.below(2) == 0 { 1 } else { -1 };
                        let hops = self.rng_waves.range_i32(i32::from(edef.circle.0), i32::from(edef.circle.1)) as u16;
                        SpawnAt::Air { entry, dir, hops }
                    }
                };
                let tick = self.tick.saturating_add(g.start).saturating_add(k.saturating_mul(g.every));
                self.pending.push(Pending { tick, seq: self.next_seq, enemy: g.enemy, wave: self.wave, at });
                self.next_seq += 1;
                self.wave_stats[w].pending += 1;
            }
        }
        // Latest first, so the next spawn is always at the back.
        self.pending.sort_by_key(|p| Reverse((p.tick, p.seq)));
        self.next_wave_tick = (usize::from(self.wave) < content.waves.len()).then(|| self.tick + def.duration);
        if self.wave == content.rules.nature.from_wave {
            self.refresh_roots(content, ev);
        }
    }

    fn spawn_due(&mut self, content: &Content, ev: &mut Vec<Event>) {
        while self.pending.last().is_some_and(|p| p.tick <= self.tick) {
            let p = self.pending.pop().expect("checked");
            self.wave_stats[usize::from(p.wave) - 1].pending -= 1;
            self.spawn(content, p.enemy, p.wave, p.at, ev);
        }
    }

    fn spawn(&mut self, content: &Content, kind: EnemyKind, wave: u16, at: SpawnAt, ev: &mut Vec<Event>) {
        let def = content.enemy(kind);
        // Content bounds keep this within i32 (100 000 HP x 20); the clamp is belt and braces.
        let hp = (i64::from(def.hp) * i64::from(content.waves[usize::from(wave) - 1].hp_scale) / 1000).clamp(1, i64::from(i32::MAX)) as i32;
        let motion = match at {
            SpawnAt::Ground(c) => Motion::Ground { from: c, to: c, progress: 0, len: 0, leap: true },
            SpawnAt::Air { entry, dir, hops } => {
                let start = content.map.air.entries[usize::from(entry)];
                self.air_leg(content, content.map.air.ring[usize::from(start)], start, dir, hops)
            }
        };
        let id = self.next_enemy;
        self.next_enemy += 1;
        let mut el = EnemyEl::default();
        if let Some(sh) = def.shield {
            el.shield_hp = Self::scaled_shield_hp(content, def, wave);
            el.next_shield = self.tick.saturating_add(sh.every);
        }
        let mut e = Enemy {
            id,
            kind,
            wave,
            hp,
            max_hp: hp,
            pos: Pos::default(),
            motion,
            slow: 0,
            slow_until: 0,
            attacking: None,
            remaining: 0,
            alive: true,
            carry: 0,
            next_summon: self.tick + def.summon.map_or(0, |s| s.every),
            stuck: 0,
            el,
        };
        self.place(content, &mut e);
        ev.push(Event::Spawned { enemy: id, kind, pos: e.pos });
        self.enemies.push(e);
        let s = &mut self.wave_stats[usize::from(wave) - 1];
        s.spawned += 1;
        s.alive += 1;
    }

    fn summon(&mut self, content: &Content, ev: &mut Vec<Event>) {
        let mut calls = Vec::new();
        for i in 0..self.enemies.len() {
            let e = self.enemies[i];
            // An enemy in furor calls no more: what its wave was to bring has come by its hour,
            // so no enemy of a wave is born after it (a run's length stays the sum DESIGN states).
            if let (true, Some(s), Some(cell)) = (e.alive, content.enemy(e.kind).summon, e.cell()) {
                if self.tick >= e.next_summon && !self.in_furor(content, &e) {
                    self.enemies[i].next_summon = self.tick + s.every;
                    calls.push((s, cell, e.wave));
                }
            }
        }
        for (s, cell, wave) in calls {
            for _ in 0..s.count {
                self.spawn(content, s.enemy, wave, SpawnAt::Ground(cell), ev);
            }
        }
    }

    fn air_leg(&self, content: &Content, at: Pos, ring_idx: u16, dir: i8, hops_left: u16) -> Motion {
        let air = &content.map.air;
        if hops_left > 0 {
            let n = air.ring.len() as i32;
            let next = (i32::from(ring_idx) + i32::from(dir)).rem_euclid(n) as u16;
            let to = air.ring[usize::from(next)];
            Motion::Air { from: at, to, progress: 0, len: at.dist(to), ring: next, dir, hops_left: hops_left - 1, diving: false }
        } else {
            let to = air.dive_target;
            Motion::Air { from: at, to, progress: 0, len: at.dist(to), ring: ring_idx, dir, hops_left: 0, diving: true }
        }
    }

    /// Updates an enemy's position and remaining distance from its motion.
    fn place(&self, content: &Content, e: &mut Enemy) {
        let map = &content.map;
        match e.motion {
            Motion::Ground { from, to, progress, len, .. } => {
                e.pos = Pos::lerp(map.cell(from).pos, map.cell(to).pos, progress, len);
                let class = class_of(content.enemy(e.kind));
                let rest = self.fields.remaining(class, content.enemy(e.kind).leaps, to);
                e.remaining = if rest == UNREACHABLE { UNREACHABLE } else { rest.saturating_add(len - progress) };
            }
            Motion::Air { from, to, progress, len, hops_left, diving, .. } => {
                e.pos = Pos::lerp(from, to, progress, len);
                let seg = map.air.ring[0].dist(map.air.ring[1]);
                let dive = if diving { 0 } else { map.air.ring_half };
                e.remaining = (len - progress) + i32::from(hops_left) * seg + dive;
            }
        }
    }

    fn speed_permille(&self, content: &Content, e: &Enemy, climbing: bool) -> i64 {
        let mut f = 1000i64;
        // Slowed and rooted only while it can be held (not in furor: [`World::can_hold`]).
        let held = self.can_hold(content, e);
        if held && e.is_slowed(self.tick) {
            f = f * i64::from(1000 - e.slow) / 1000;
        }
        if let (true, Some(c)) = (held, e.cell()) {
            if self.root_slows(c) {
                f = f * i64::from(1000 - content.rules.nature.slow) / 1000;
            }
        }
        if climbing {
            f = f * i64::from(content.enemy(e.kind).climb_speed) / 1000;
        }
        f
    }

    /// Converts this tick's speed into whole millimetres, carrying the remainder.
    fn budget(e: &mut Enemy, speed: i32, permille: i64) -> i32 {
        let den = i64::from(TICK_HZ) * 1000;
        let num = i64::from(speed) * permille + e.carry;
        e.carry = num % den;
        (num / den) as i32
    }

    fn move_enemies(&mut self, content: &Content, ev: &mut Vec<Event>) {
        for i in 0..self.enemies.len() {
            if !self.enemies[i].alive {
                continue;
            }
            let mut e = self.enemies[i];
            let def = content.enemy(e.kind);
            if self.in_furor(content, &e) {
                self.furor(content, &mut e, ev);
            }
            match e.motion {
                Motion::Ground { .. } => self.move_ground(content, &mut e, def, ev),
                Motion::Air { .. } => self.move_air(content, &mut e, def, ev),
            }
            self.place(content, &mut e);
            self.enemies[i] = e;
            if self.outcome != Outcome::Running {
                break;
            }
        }
    }

    fn move_ground(&mut self, content: &Content, e: &mut Enemy, def: &EnemyDef, ev: &mut Vec<Event>) {
        let map = &content.map;
        let class = class_of(def);
        let Motion::Ground { from, to, .. } = e.motion else { return };
        // The elements first: frozen or staggered, it stands; shoved, it goes back this tick.
        if e.el != EnemyEl::default() && self.held_by_elements(content, e, def) {
            e.attacking = None;
            return;
        }
        let climbing = map.cell(from).is_cliff_climb() || map.cell(to).is_cliff_climb();
        let mut left = World::budget(e, def.speed, self.speed_permille(content, e, climbing));
        let was_attacking = e.attacking.take();
        // A few edges per tick at most; the bound only guards against zero-length loops.
        for _ in 0..8 {
            let Motion::Ground { from, to, progress, len, leap } = e.motion else { return };
            if progress < len {
                let adv = left.min(len - progress);
                left -= adv;
                e.motion = Motion::Ground { from, to, progress: progress + adv, len, leap };
                if progress + adv < len {
                    return;
                }
                continue;
            }
            let at = to;
            let kind = map.cell(at).kind;
            if kind == CellKind::Graveyard {
                self.leak(e, def, ev);
                return;
            }
            let jumper = def.leaps;
            // The seeded roll: an optional shortcut while a walking route exists. (When a leap
            // is the only open route, `route` below leaps without rolling.)
            if !leap && kind == CellKind::Jump && jumper && def.jump_chance > 0 {
                if let Some(p) = self.jump_target(content, class, at, def) {
                    if self.rng_jump.chance_permille(def.jump_chance as u32) {
                        e.motion = Motion::Ground { from: at, to: p, progress: 0, len: map.jump_cost(at, p), leap: true };
                        ev.push(Event::Jumped { enemy: e.id, from: at, to: p });
                        continue;
                    }
                }
            }
            let route = if def.sapper { self.fields.sapper_route(map, class, &self.blocked, at) } else { self.fields.route(map, class, jumper, &self.blocked, at) };
            if route != Route::Stuck {
                e.stuck = 0;
            }
            // An exploding sapper that reaches a wall bursts on it.
            if let (Route::Attack(_), Some(_)) = (route, def.burst) {
                self.burst_on_wall(e);
                return;
            }
            match route {
                Route::Step(n) => {
                    let len = map.links(at).iter().find(|l| l.to == n).map_or(0, |l| l.cost);
                    e.motion = Motion::Ground { from: at, to: n, progress: 0, len, leap: false };
                    if left == 0 {
                        return;
                    }
                }
                Route::Attack(w) => {
                    e.motion = Motion::Ground { from: at, to: at, progress: 0, len: 0, leap: true };
                    e.carry = 0;
                    e.attacking = Some(w);
                    if was_attacking != Some(w) {
                        ev.push(Event::AttackingWall { enemy: e.id, wall: w });
                    }
                    self.damage_wall(content, w, def.wall_damage, ev);
                    return;
                }
                Route::Leap(p) => {
                    e.motion = Motion::Ground { from: at, to: p, progress: 0, len: map.jump_cost(at, p), leap: true };
                    ev.push(Event::Jumped { enemy: e.id, from: at, to: p });
                }
                Route::Stuck => {
                    e.motion = Motion::Ground { from: at, to: at, progress: 0, len: 0, leap: true };
                    e.carry = 0;
                    e.stuck += 1;
                    if e.stuck >= STRANDED_TICKS {
                        e.alive = false;
                        let s = &mut self.wave_stats[usize::from(e.wave) - 1];
                        s.stranded += 1;
                        s.alive -= 1;
                        ev.push(Event::Stranded { enemy: e.id, kind: e.kind, pos: map.cell(at).pos });
                    }
                    return;
                }
            }
        }
    }

    /// The partner a runner may leap to by chance from jump point `at` while it still has a
    /// walking route: open, reaching the graveyard on foot, and at most `jump_detour` farther
    /// from it than `at` is.
    fn jump_target(&self, content: &Content, class: Class, at: CellId, def: &EnemyDef) -> Option<CellId> {
        let open = self.fields.open(class);
        let here = open[at.index()];
        if here == UNREACHABLE {
            return None;
        }
        let mut best: Option<CellId> = None;
        for &p in content.map.jump_partners(at) {
            let d = open[p.index()];
            if self.blocked[p.index()] || d == UNREACHABLE || i64::from(d) > i64::from(here) + i64::from(def.jump_detour) {
                continue;
            }
            if best.is_none_or(|b| d < open[b.index()]) {
                best = Some(p);
            }
        }
        best
    }

    fn move_air(&mut self, content: &Content, e: &mut Enemy, def: &EnemyDef, ev: &mut Vec<Event>) {
        if e.el != EnemyEl::default() && self.held_by_elements(content, e, def) {
            return;
        }
        let mut left = World::budget(e, def.speed, self.speed_permille(content, e, false));
        for _ in 0..8 {
            let Motion::Air { from, to, progress, len, ring, dir, hops_left, diving } = e.motion else { return };
            if progress < len {
                let adv = left.min(len - progress);
                left -= adv;
                e.motion = Motion::Air { from, to, progress: progress + adv, len, ring, dir, hops_left, diving };
                if progress + adv < len {
                    return;
                }
                continue;
            }
            if diving {
                self.leak(e, def, ev);
                return;
            }
            e.motion = self.air_leg(content, to, ring, dir, hops_left);
        }
    }

    fn leak(&mut self, e: &mut Enemy, def: &EnemyDef, ev: &mut Vec<Event>) {
        e.alive = false;
        let lost = def.tombstones.min(self.tombstones);
        self.tombstones -= lost;
        let s = &mut self.wave_stats[usize::from(e.wave) - 1];
        s.leaked += 1;
        s.alive -= 1;
        s.tombstones_lost += lost;
        ev.push(Event::TombstonesLost { enemy: e.id, kind: e.kind, lost, remaining: self.tombstones });
        if self.tombstones <= 0 && self.outcome == Outcome::Running {
            self.outcome = Outcome::Lost;
            ev.push(Event::Lost);
        }
    }

    fn damage_wall(&mut self, content: &Content, cell: CellId, dmg: i32, ev: &mut Vec<Event>) {
        let Some(w) = self.walls.get_mut(&cell) else { return };
        // Quarters rounded up: 4 above 75 %, 3 down to 50 %, ... so the event fires at the marks.
        let quarter = |hp: i32, max: i32| {
            let max = i64::from(max.max(1));
            (i64::from(hp.max(0)) * 4 + max - 1) / max
        };
        let before = quarter(w.hp, w.max_hp);
        w.hp -= dmg;
        if w.hp <= 0 {
            self.walls.remove(&cell);
            self.rubble_gone(cell);
            ev.push(Event::WallBroken { cell });
            self.set_blocked(content, cell, false);
        } else if quarter(w.hp, w.max_hp) != before {
            ev.push(Event::WallDamaged { cell, hp: w.hp, max_hp: w.max_hp });
        }
    }

    fn enemy_index(&self, id: EnemyId) -> Option<usize> {
        self.enemies.binary_search_by_key(&id, |e| e.id).ok()
    }

    /// Range across faces: always within `range` (3D), and when the enemy is on another face
    /// than the stone, the stone must stand within `edge_reach` of the rim those faces share.
    /// Flyers are in open sky: range alone decides.
    fn in_range(&self, content: &Content, c: &Cell, range: i32, e: &Enemy) -> bool {
        if c.pos.dist2(e.pos) > i64::from(range) * i64::from(range) {
            return false;
        }
        match e.face(content) {
            None => true,
            Some(f) if f == c.face => true,
            Some(f) => content.map.rim_distance(c.pos, c.face, f).is_some_and(|d| d <= content.rules.edge_reach),
        }
    }

    fn eligible(&self, content: &Content, c: &Cell, def: &StoneDef, t: &Tier, e: &Enemy) -> bool {
        e.alive && def.targets.hits(content.enemy(e.kind).flies()) && self.in_range(content, c, t.range, e)
    }

    fn pick_target(&self, content: &Content, c: &Cell, def: &StoneDef, t: &Tier) -> Option<usize> {
        let mut best: Option<(i64, usize)> = None;
        for (i, e) in self.enemies.iter().enumerate() {
            if !self.eligible(content, c, def, t, e) {
                continue;
            }
            let rem = i64::from(e.remaining);
            let key = match def.policy {
                Policy::First => rem,
                Policy::Last => -rem,
                Policy::Strongest => -i64::from(e.hp) * (1 << 32) + rem,
                Policy::Closest => c.pos.dist2(e.pos),
            };
            // Enemies are in id order, so a strict `<` gives ties to the lowest id.
            if best.is_none_or(|(b, _)| key < b) {
                best = Some((key, i));
            }
        }
        best.map(|(_, i)| i)
    }

    fn fire_stones(&mut self, content: &Content, ev: &mut Vec<Event>) {
        // Walk the stones in cell order by key, so firing can borrow `self` mutably without
        // collecting them into a per-tick vector.
        let mut cursor: Option<CellId> = None;
        loop {
            let next = match cursor {
                None => self.stones.iter().next(),
                Some(c) => self.stones.range((Excluded(c), Unbounded)).next(),
            };
            let Some((&cell, &s)) = next else { break };
            cursor = Some(cell);
            if self.tick < s.ready_at {
                continue;
            }
            let def = content.stone(s.kind);
            let t = def.tiers[usize::from(s.tier)];
            let c = content.map.cell(cell);
            let fired = match def.attack {
                Attack::Pulse => {
                    let boost = self.aura_boost_for(content, cell);
                    let dmg = Self::apply_aura(t.damage, boost);
                    let mut n = 0u16;
                    for i in 0..self.enemies.len() {
                        if self.eligible(content, c, def, &t, &self.enemies[i]) {
                            n = n.saturating_add(1);
                            self.slow_enemy(content, i, t.slow, t.slow_ticks);
                            let before = self.hurt(content, i, dmg, ev);
                            if t.el.wet_ticks > 0 {
                                self.hit_elements(content, i, &t.el, before, ev);
                            }
                        }
                    }
                    if n > 0 {
                        ev.push(Event::Pulsed { stone: cell, affected: n });
                    }
                    n > 0
                }
                Attack::Bolt | Attack::Lob => match self.pick_target(content, c, def, &t) {
                    Some(i) => {
                        let target = self.enemies[i];
                        let id = self.next_projectile;
                        self.next_projectile += 1;
                        let origin = muzzle(c);
                        let aura_boost = self.aura_boost_for(content, cell);
                        self.projectiles.push(Projectile {
                            id,
                            stone: s.kind,
                            tier: s.tier,
                            origin,
                            pos: origin,
                            aim: target.pos,
                            target: Some(target.id),
                            homing: def.attack == Attack::Bolt,
                            aura_boost,
                            done: false,
                        });
                        ev.push(Event::Shot { stone: cell, projectile: id, target: target.id });
                        true
                    }
                    None => false,
                },
                Attack::Strike => self.strike(content, cell, c, def, &t, ev),
                Attack::Gust => self.gust(content, cell, c, def, &t, ev),
                Attack::Heave => self.heave(content, cell, c, def, &t, ev),
            };
            if fired {
                self.stones.get_mut(&cell).expect("stone").ready_at = self.tick + t.cooldown;
            }
        }
    }

    /// A stone's slow on enemy `i` (none once it is in furor: [`World::can_hold`]).
    fn slow_enemy(&mut self, content: &Content, i: usize, permille: i32, ticks: u32) {
        let tick = self.tick;
        if permille <= 0 || !self.enemies[i].alive || !self.can_hold(content, &self.enemies[i]) {
            return;
        }
        let e = &mut self.enemies[i];
        if tick >= e.slow_until || permille >= e.slow {
            e.slow = permille;
            e.slow_until = e.slow_until.max(tick + ticks);
        }
    }

    /// Hurts enemy `i`; returns the enemy as it was before the hit ([`elements::Before`]), which
    /// is what the hit's elements are decided from.
    fn hurt(&mut self, content: &Content, i: usize, dmg: i32, ev: &mut Vec<Event>) -> elements::Before {
        let before = self.before(i);
        if dmg <= 0 || !self.enemies[i].alive {
            return before;
        }
        // A frozen enemy shatters on the next hit, with the frost's bonus (elements only).
        let mut dmg = if before.frozen { self.shatter(i, dmg, ev) } else { dmg };
        let tick = self.tick;
        let e = &mut self.enemies[i];
        if e.el.shield_hp > 0 {
            let bonus = before.frozen || e.el.wet(tick);
            let eff = if bonus {
                (i64::from(dmg) * 3 / 2).min(i64::from(i32::MAX)) as i32
            } else {
                dmg
            };
            if eff <= e.el.shield_hp {
                e.el.shield_hp -= eff;
                return before;
            }
            let leftover = eff - e.el.shield_hp;
            e.el.shield_hp = 0;
            dmg = if bonus { (i64::from(leftover) * 2 / 3) as i32 } else { leftover };
        }
        e.hp -= dmg;
        if e.hp > 0 {
            return before;
        }
        // Ice that shatters takes the fuse with it: a frozen exploder dies without a blast.
        self.kill(content, i, !before.frozen, ev);
        before
    }

    /// Enemy `i` dies to the player's stones: dust, the wave's count, and (for an exploding
    /// enemy, when `burst`) its blast.
    fn kill(&mut self, content: &Content, i: usize, burst: bool, ev: &mut Vec<Event>) {
        let e = &mut self.enemies[i];
        if !e.alive {
            return;
        }
        e.alive = false;
        if burst && content.enemy(e.kind).burst.is_some() {
            self.bursts.push(e.id);
        }
        let e = &self.enemies[i];
        let (id, kind, pos, wave) = (e.id, e.kind, e.pos, e.wave);
        let (lo, hi) = content.enemy(kind).dust;
        let dust = self.rng_drops.range_i32(lo, hi);
        let s = &mut self.wave_stats[usize::from(wave) - 1];
        s.killed += 1;
        s.alive -= 1;
        s.dust_from_kills = s.dust_from_kills.saturating_add(dust);
        ev.push(Event::Died { enemy: id, kind, pos });
        self.gain(dust, DustSource::Kill, ev);
    }

    fn move_projectiles(&mut self, content: &Content, ev: &mut Vec<Event>) {
        for k in 0..self.projectiles.len() {
            let mut p = self.projectiles[k];
            let def = content.stone(p.stone);
            let t = def.tiers[usize::from(p.tier)];
            if p.homing {
                if let Some(tid) = p.target {
                    match self.enemy_index(tid) {
                        Some(i) if self.enemies[i].alive => p.aim = self.enemies[i].pos,
                        _ => p.target = None,
                    }
                }
            }
            let (pos, arrived) = p.pos.step_toward(p.aim, t.projectile_speed);
            p.pos = pos;
            if arrived {
                p.done = true;
                self.impact(content, &p, def, &t, ev);
            }
            self.projectiles[k] = p;
        }
        self.projectiles.retain(|p| !p.done);
    }

    fn impact(&mut self, content: &Content, p: &Projectile, def: &StoneDef, t: &Tier, ev: &mut Vec<Event>) {
        let dmg = Self::apply_aura(t.damage, p.aura_boost);
        if t.splash > 0 {
            ev.push(Event::Exploded { projectile: p.id, pos: p.aim });
            let r2 = i64::from(t.splash) * i64::from(t.splash);
            for i in 0..self.enemies.len() {
                let e = &self.enemies[i];
                if e.alive && def.targets.hits(content.enemy(e.kind).flies()) && e.pos.dist2(p.aim) <= r2 {
                    self.hit(content, i, p.id, t, dmg, ev);
                }
            }
            if t.el.burn > 0 {
                self.splash_fire(content, p.aim, t.splash, ev);
            }
            return;
        }
        match p.target.and_then(|id| self.enemy_index(id)) {
            Some(i) if self.enemies[i].alive => self.hit(content, i, p.id, t, dmg, ev),
            _ => ev.push(Event::Missed { projectile: p.id }),
        }
    }

    fn hit(&mut self, content: &Content, i: usize, projectile: ProjectileId, t: &Tier, dmg: i32, ev: &mut Vec<Event>) {
        ev.push(Event::Hit { projectile, enemy: self.enemies[i].id, damage: dmg });
        self.slow_enemy(content, i, t.slow, t.slow_ticks);
        let before = self.hurt(content, i, dmg, ev);
        if !t.el.is_zero() {
            self.hit_elements(content, i, &t.el, before, ev);
        }
    }

    fn finish_tick(&mut self, ev: &mut Vec<Event>) {
        self.enemies.retain(|e| e.alive);
        if self.outcome != Outcome::Running {
            return;
        }
        for (i, s) in self.wave_stats.iter_mut().enumerate() {
            if s.started_at.is_some() && s.cleared_at.is_none() && s.pending == 0 && s.alive == 0 {
                s.cleared_at = Some(self.tick);
                ev.push(Event::WaveCleared { wave: i as u16 + 1 });
            }
        }
        if self.outcome == Outcome::Running
            && usize::from(self.wave) == self.wave_stats.len()
            && self.wave_stats.iter().all(|s| s.cleared_at.is_some())
        {
            self.outcome = Outcome::Won;
            ev.push(Event::Won);
        }
    }

    // ---- verification and debugging ----

    /// A 64-bit hash of the entire simulation state (content included), in a fixed order.
    /// Same seed + same commands → same hash every tick, on every machine.
    fn hash(&self, content: &Content) -> u64 {
        let mut h = StableHasher::with_seed(0x5e9_5747e);
        let w32 = |h: &mut StableHasher, v: u32| h.write_u32(v);
        let wi = |h: &mut StableHasher, v: i32| h.write_i64(i64::from(v));
        let wopt = |h: &mut StableHasher, v: Option<u32>| {
            h.write_bool(v.is_some());
            h.write_u32(v.unwrap_or(0));
        };
        h.write_u64(content.hash);
        h.write_u64(self.seed);
        w32(&mut h, self.tick);
        w32(&mut h, u32::from(self.wave));
        wopt(&mut h, self.next_wave_tick);
        wi(&mut h, self.dust);
        wi(&mut h, self.tombstones);
        h.write_u8(self.outcome as u8);
        for r in [self.rng_waves, self.rng_jump, self.rng_drops] {
            let (s, i) = r.to_parts();
            h.write_u64(s);
            h.write_u64(i);
        }
        w32(&mut h, self.next_enemy);
        w32(&mut h, self.next_projectile);
        w32(&mut h, self.next_seq);
        h.write_u64(self.pending.len() as u64);
        for p in &self.pending {
            w32(&mut h, p.tick);
            w32(&mut h, p.seq);
            h.write_u8(p.enemy.0);
            w32(&mut h, u32::from(p.wave));
            match p.at {
                SpawnAt::Ground(c) => {
                    h.write_u8(0);
                    w32(&mut h, u32::from(c.0));
                }
                SpawnAt::Air { entry, dir, hops } => {
                    h.write_u8(1);
                    w32(&mut h, u32::from(entry));
                    wi(&mut h, i32::from(dir));
                    w32(&mut h, u32::from(hops));
                }
            }
        }
        h.write_u64(self.enemies.len() as u64);
        for e in &self.enemies {
            w32(&mut h, e.id);
            h.write_u8(e.kind.0);
            w32(&mut h, u32::from(e.wave));
            wi(&mut h, e.hp);
            wi(&mut h, e.max_hp);
            for v in [e.pos.x, e.pos.y, e.pos.z, e.slow, e.remaining] {
                wi(&mut h, v);
            }
            w32(&mut h, e.slow_until);
            wopt(&mut h, e.attacking.map(|c| u32::from(c.0)));
            h.write_bool(e.alive);
            h.write_i64(e.carry);
            w32(&mut h, e.next_summon);
            w32(&mut h, e.stuck);
            match e.motion {
                Motion::Ground { from, to, progress, len, leap } => {
                    h.write_u8(0);
                    w32(&mut h, u32::from(from.0));
                    w32(&mut h, u32::from(to.0));
                    wi(&mut h, progress);
                    wi(&mut h, len);
                    h.write_bool(leap);
                }
                Motion::Air { from, to, progress, len, ring, dir, hops_left, diving } => {
                    h.write_u8(1);
                    for v in [from.x, from.y, from.z, to.x, to.y, to.z, progress, len, i32::from(dir)] {
                        wi(&mut h, v);
                    }
                    w32(&mut h, u32::from(ring));
                    w32(&mut h, u32::from(hops_left));
                    h.write_bool(diving);
                }
            }
        }
        h.write_u64(self.stones.len() as u64);
        for (c, s) in &self.stones {
            w32(&mut h, u32::from(c.0));
            h.write_u8(s.kind.0);
            h.write_u8(s.tier);
            wi(&mut h, s.invested);
            w32(&mut h, s.ready_at);
        }
        h.write_u64(self.walls.len() as u64);
        for (c, w) in &self.walls {
            w32(&mut h, u32::from(c.0));
            wi(&mut h, w.hp);
            wi(&mut h, w.max_hp);
            wi(&mut h, w.cost);
        }
        h.write_u64(self.projectiles.len() as u64);
        for p in &self.projectiles {
            w32(&mut h, p.id);
            h.write_u8(p.stone.0);
            h.write_u8(p.tier);
            for v in [p.origin.x, p.origin.y, p.origin.z, p.pos.x, p.pos.y, p.pos.z, p.aim.x, p.aim.y, p.aim.z] {
                wi(&mut h, v);
            }
            wopt(&mut h, p.target);
            h.write_bool(p.homing);
            if content.has_aura() {
                wi(&mut h, p.aura_boost);
            }
        }
        for s in &self.wave_stats {
            wopt(&mut h, s.started_at);
            wopt(&mut h, s.cleared_at);
            for v in [s.spawned, s.killed, s.leaked, s.pending, s.alive] {
                w32(&mut h, v);
            }
            wi(&mut h, s.tombstones_lost);
            w32(&mut h, s.stranded);
            wi(&mut h, s.dust_from_kills);
        }
        // The elements' state, only where the content has elements (the shipped maps hash as
        // they did before the elements existed).
        if content.elemental() {
            self.hash_elements(content, &mut h);
        }
        h.finish()
    }

    /// The map with stones (their glyph), walls (`=`) and ground enemies (their glyph, or a
    /// count when several share a cell) drawn in, under a one-line status header.
    fn ascii(&self, content: &Content) -> String {
        let mut count = vec![0u32; content.map.cells().len()];
        let mut glyph = vec![' '; content.map.cells().len()];
        for e in &self.enemies {
            if let Some(c) = e.cell() {
                count[c.index()] += 1;
                glyph[c.index()] = content.enemy(e.kind).glyph;
            }
        }
        let flying = self.enemies.iter().filter(|e| e.cell().is_none()).count();
        let mut out = format!(
            "tick {} ({}s)  wave {}/{}  dust {}  tombstones {}  enemies {} ({} flying)  {:?}\n",
            self.tick,
            self.tick / TICK_HZ,
            self.wave,
            content.waves.len(),
            self.dust,
            self.tombstones,
            self.enemies.len(),
            flying,
            self.outcome
        );
        out.push_str(&content.map.ascii_with(|id| {
            if let Some(s) = self.stones.get(&id) {
                return Some(content.stone(s.kind).glyph);
            }
            if self.walls.contains_key(&id) {
                return Some('=');
            }
            match count[id.index()] {
                0 if content.map.blocking_prop(id).is_some() => Some('%'),
                0 => None,
                1 => Some(glyph[id.index()]),
                n @ 2..=9 => char::from_digit(n, 10),
                _ => Some('+'),
            }
        }));
        if content.map.props.iter().any(|p| p.blocks_build) {
            out.push_str("props: % a prop that blocks building (map props, blocks_build)\n");
        }
        out
    }
}

pub(crate) fn class_of(def: &EnemyDef) -> Class {
    if def.climbs() {
        Class::Climber
    } else {
        Class::Walker
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enemy(state: &State, motion: Motion) -> Enemy {
        let mut e = Enemy {
            id: 1,
            kind: EnemyKind(0),
            wave: 1,
            hp: 1000,
            max_hp: 1000,
            pos: Pos::default(),
            motion,
            slow: 0,
            slow_until: 0,
            attacking: None,
            remaining: 0,
            alive: true,
            carry: 0,
            next_summon: 0,
            stuck: 0,
            el: EnemyEl::default(),
        };
        state.w.place(&state.content, &mut e);
        e
    }

    #[test]
    fn range_across_faces_needs_a_stone_near_the_rim() {
        let state = State::new(Arc::new(Content::builtin()), 1);
        let c = &*state.content;
        let cell = |s: &str| *c.map.cell(c.map.cell_ref(s).unwrap());
        let standing = |s: &str| {
            let id = cell(s).id;
            enemy(&state, Motion::Ground { from: id, to: id, progress: 0, len: 0, leap: true })
        };
        let in_range = |stone: &Cell, range: i32, e: &Enemy| state.w.in_range(c, stone, range, e);

        let on_cliff = standing("north:4,1");
        let near = cell("top:5,1"); // 3 m from the north rim: exactly edge_reach
        let far = cell("top:5,2"); // 5 m from it
        assert!(near.pos.dist(on_cliff.pos) <= 7_000 && far.pos.dist(on_cliff.pos) <= 7_000, "both within 7 m in 3D");
        assert!(in_range(&near, 7_000, &on_cliff), "near the rim: sees down the cliff");
        assert!(!in_range(&far, 7_000, &on_cliff), "too far from the rim to look over it");
        assert!(!in_range(&near, 5_000, &on_cliff), "the range itself still applies");

        let on_top = standing("top:4,3");
        assert!(in_range(&far, 7_000, &on_top), "same face: range alone");

        // A ledge mid-cliff covers its own face, but not the top: it is 6.25 m below the rim.
        let ledge = cell("north:7,2");
        assert!(in_range(&ledge, 7_000, &on_cliff));
        let top_lane = standing("top:4,1");
        assert!(ledge.pos.dist(top_lane.pos) <= 12_000 && !in_range(&ledge, 12_000, &top_lane));

        // Flyers are in open sky: distance alone decides.
        let ring = &c.map.air.ring;
        let flyer = enemy(&state, Motion::Air { from: ring[4], to: ring[5], progress: 0, len: 1, ring: 5, dir: 1, hops_left: 3, diving: false });
        assert!(in_range(&near, 12_000, &flyer) && !in_range(&near, 9_000, &flyer));
        assert_eq!(flyer.face(c), None);
        assert_eq!(on_cliff.face(c), Some(Face::North));
    }

    #[test]
    fn targeting_policies_pick_by_data() {
        let mut state = State::new(Arc::new(Content::builtin()), 1);
        let content = Arc::clone(&state.content);
        let c = &*content;
        let id = |s: &str| c.map.cell_ref(s).unwrap();
        let mut put = |n: u32, cell: &str, hp: i32| {
            let at = id(cell);
            let mut e = enemy(&state, Motion::Ground { from: at, to: at, progress: 0, len: 0, leap: true });
            (e.id, e.hp) = (n, hp);
            state.w.enemies.push(e);
        };
        // Along the central lane: 3 is nearest the graveyard, 1 the farthest; 2 is the toughest.
        put(1, "top:9,17", 5_000);
        put(2, "top:9,16", 9_000);
        put(3, "top:9,15", 5_000);
        put(4, "top:9,14", 9_000); // as tough as 2 but nearer the graveyard
        let stone = *c.map.cell(id("top:10,15"));
        let mut def = c.stone(c.stone_kind("warding").unwrap()).clone();
        let t = def.tiers[0];
        let pick = |def: &StoneDef| state.w.pick_target(c, &stone, def, &t).map(|i| state.w.enemies[i].id);
        for (policy, want) in [(Policy::First, 4), (Policy::Last, 1), (Policy::Strongest, 4), (Policy::Closest, 3)] {
            def.policy = policy;
            assert_eq!(pick(&def), Some(want), "{policy:?}");
        }
        def.targets = crate::content::Targets::Air;
        assert_eq!(pick(&def), None, "no flyers in range");
    }

    #[test]
    fn an_enemy_with_no_route_at_all_is_stranded_not_kept_forever() {
        // Validated content can't produce this; plant a walker on a cliff lane by hand.
        let mut state = State::new(Arc::new(Content::builtin()), 1);
        let at = state.content.map.cell_ref("north:4,3").unwrap();
        let mut e = enemy(&state, Motion::Ground { from: at, to: at, progress: 0, len: 0, leap: true });
        e.kind = state.content.enemy_kind("runner").unwrap();
        state.w.enemies.push(e);
        state.w.wave_stats[0].alive = 1;
        let mut ev = Vec::new();
        for _ in 0..STRANDED_TICKS - 1 {
            state.step_into(&[], &mut ev);
        }
        assert_eq!(state.enemies().len(), 1, "still waiting");
        state.step_into(&[], &mut ev);
        assert!(state.enemies().is_empty());
        assert!(matches!(ev.last(), Some(Event::Stranded { enemy: 1, .. })), "{:?}", ev.last());
        assert_eq!((state.wave_stats()[0].stranded, state.wave_stats()[0].alive), (1, 0));
    }

    #[test]
    fn step_into_matches_step() {
        let content = Arc::new(Content::builtin());
        let (mut a, mut b) = (State::new(content.clone(), 4), State::new(content, 4));
        let mut buf = Vec::new();
        for _ in 0..3000 {
            buf.clear();
            b.step_into(&[Command::CallWave], &mut buf);
            assert_eq!(a.step(&[Command::CallWave]), buf);
        }
        assert_eq!(a.hash(), b.hash());
    }

    #[test]
    fn remaining_distance_orders_targets() {
        let state = State::new(Arc::new(Content::builtin()), 1);
        let c = &*state.content;
        let id = |s: &str| c.map.cell_ref(s).unwrap();
        let walking = |from: &str, to: &str, progress: i32| {
            enemy(&state, Motion::Ground { from: id(from), to: id(to), progress, len: 2_000, leap: false })
        };
        // A walker (kind 1 = runner) halfway up the central lane.
        let mut e = walking("top:9,15", "top:9,14", 500);
        e.kind = EnemyKind(1);
        state.w.place(c, &mut e);
        // 3 cells from top:9,14 to the graveyard, plus the 1.5 m left on this edge.
        assert_eq!(e.remaining, 6_000 + 1_500);
        assert_eq!(e.pos, Pos::new(-1_000, 0, 10_500));
    }

    #[test]
    fn wet_shield_break_scales_leftover_damage_back_to_unamplified_hp_damage() {
        let content = Arc::new(Content::builtin());
        let mut state = State::new(content.clone(), 1);
        let at = content.map.cell_ref("top:9,15").unwrap();
        let mut e = enemy(&state, Motion::Ground { from: at, to: at, progress: 0, len: 0, leap: true });
        e.hp = 1_000;
        e.max_hp = 1_000;
        e.el.shield_hp = 40;
        e.el.wet_until = state.w.tick + 100;
        state.w.enemies.push(e);

        let mut ev = Vec::new();
        let _ = state.w.hurt(&content, 0, 100, &mut ev);
        // Wet gives 1.5x shield damage (150 vs 40 shield -> 110 leftover), scaled back by 2/3 -> 73 HP damage.
        assert_eq!(state.w.enemies[0].el.shield_hp, 0);
        assert_eq!(state.w.enemies[0].hp, 1_000 - 73);
    }
}
