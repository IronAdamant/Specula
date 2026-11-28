//! The simulation: nodes, their state, the acts that change it, and the step.

use crate::config::{Config, Material, MAX_FUEL_S};
use crate::error::ElementaError;
use crate::grid::{
    box_gap, cell_box, cell_of, cells_in, holds, log2_ceil, node_cells, reach_box, sort_ops, Changes, Grid, MAX_COORD, MAX_NODE_CELLS,
};
use specula_core::hash::{avalanche, StableHasher};
use specula_core::json::Json;
use specula_core::math::Vec3;
use specula_core::rng::Rng;

// The model's constants: the engine's own, chosen for a game that reads and predicts well, not
// taken from a measurement (docs/design/EFFECTUS.md, "Elementa's numbers", says why each).

/// Spreading downwind: the lean grows by this much per m/s of wind along the gap.
pub const K_WIND: f32 = 0.25;
/// Spreading upward: the lean grows by this much for a neighbour straight above (+Y).
pub const K_UP: f32 = 0.5;
/// The least lean: a fire backing into the wind still creeps.
pub const W_MIN: f32 = 0.1;
/// Heat it takes to dry a thing from wet 1 to 0 (wetness takes heat first).
pub const LATENT: f32 = 0.5;
/// Above this wetness nothing catches.
pub const WET_BLOCK: f32 = 0.05;
/// At or above this wetness a burning thing goes out.
pub const DOUSE: f32 = 0.5;
/// Wetness a second a thing dries at ambient heat.
pub const DRY_BASE: f32 = 1.0 / 600.0;
/// More wetness a second it dries per unit of heat above ambient 0.
pub const DRY_HOT: f32 = 0.05;
/// Wetness a second a burning thing dries itself.
pub const BURN_DRY: f32 = 0.1;
/// The fraction of the gap to its flame a burning thing closes a second.
pub const FLAME_RATE: f32 = 2.0;
/// A frozen thing thaws this much above its freezing heat (so a thing at the line does not flicker).
pub const THAW_MARGIN: f32 = 0.1;
/// A thing that cools, given no heat at a step and neither burning nor waiting to catch, whose
/// heat is within this of the ambient after the step's cooling is at the ambient (2^-14).
///
/// Why this size: the least rise above the ambient that can change anything is 0.01 at the
/// ambient a world starts at (a material's `ignite` is at least 0.01 and its `freeze` at most
/// −0.01, the config's own ranges; [`THAW_MARGIN`] is 0.1 and [`WET_BLOCK`] is a wetness, not a
/// heat), so this is 164 times below it. The snap moves heat only toward the ambient, and never
/// onto or across a threshold of the node's material (its `ignite`, its `freeze`, or `freeze` +
/// [`THAW_MARGIN`]): a node whose ambient lies within 2^-14 of one of them is left to cool as
/// before (an ambient set right at grass's `ignite` would otherwise set every blade alight). So
/// it changes when a node reaches the ambient, and never what any comparison of its heat says. Its one other effect, on drying (`DRY_HOT` × heat), is at most 2^-14 × 0.05 a second,
/// under a fifth of a percent of the slowest drying ([`DRY_BASE`]). Without it, cooling in f32
/// near an ambient of 0 takes thousands of steps to settle to the bit, and every one is a step
/// that looks at the node.
pub const SETTLE_HEAT: f32 = 1.0 / 16_384.0;
/// Heat an ember gives the thing it lands on.
pub const EMBER_HEAT: f32 = 0.25;
/// How far past the reach an ember can fly in a 4 m/s wind (further in more, up to 4 times).
pub const EMBER_M: f32 = 3.0;
/// Wind it takes to carry an ember, m/s.
pub const EMBER_WIND: f32 = 1.0;
/// The strongest wind, m/s.
pub const MAX_WIND: f32 = 64.0;
/// A box's half size on an axis, at most, metres.
pub const MAX_HALF: f32 = 10_000.0;
/// Events of one kind waiting to be taken, named; the rest are counted.
pub const MAX_EVENTS_PER_KIND: usize = 64;
/// Acts (ignite, chill, wet) between two ticks.
pub const MAX_ACTS_PER_TICK: u32 = 64;
/// An act's sphere, at most, metres.
pub const MAX_ACT_RADIUS: f32 = 64.0;
/// The engine's tick rate, at most.
pub const MAX_TICK_HZ: u32 = 1000;
/// The latest tick a state may be at (a save past it is refused): 2^62, 146 million years at
/// 1,000 ticks a second, so the clock never wraps.
pub const MAX_TICK: u64 = 1 << 62;
/// `Node::ready_at` of a node not waiting to catch.
pub const NOT_READY: u64 = u64::MAX;
/// Nodes a cut query's skip list holds, at most: past it, the query ends.
pub const MAX_SKIP: usize = 1024;
/// Nodes past which the buffers are made for the node limit at once ([`Elementa::capacities`]
/// then never grow while nodes are added up to it).
pub const ROOM_AT_ONCE: usize = 1024;

/// Where a node stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    Intact = 0,
    Burning = 1,
    Burnt = 2,
    Frozen = 3,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Phase::Intact => "intact",
            Phase::Burning => "burning",
            Phase::Burnt => "burnt",
            Phase::Frozen => "frozen",
        }
    }

    pub fn from_u8(v: u8) -> Option<Phase> {
        [Phase::Intact, Phase::Burning, Phase::Burnt, Phase::Frozen].get(usize::from(v)).copied()
    }
}

/// One thing Elementa tracks: an entity's id, what it is made of, its box, and its state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    pub id: u64,
    pub material: u16,
    pub center: Vec3,
    pub half: Vec3,
    /// −1 frozen solid .. 0 ambient .. 1 white hot.
    pub heat: f32,
    /// Seconds of burning left.
    pub fuel: f32,
    /// 0 dry .. 1 soaked.
    pub wet: f32,
    pub phase: Phase,
    /// The tick its phase began.
    pub since: u64,
    /// For a node ready to catch but held by the burning limit: the tick it became ready
    /// ([`NOT_READY`] otherwise). The longest waiting catch first.
    pub ready_at: u64,
}

/// Where the next spread step starts giving heat: at the first burning node whose id is at
/// least `id`; and, when the work budget cut that node's neighbour query part-way (`cell` and
/// `next` not both 0), within its query at cell `cell` (counted in x, y, z order over the
/// query's cells), from the first neighbour in that cell whose id is at least `next`. Ids, not
/// places in a list, so a node added or removed in between moves nothing; a move that could
/// heat a neighbour twice ends the cut query instead ([`Elementa::move_node`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    pub id: u64,
    pub cell: u32,
    pub next: u64,
}

impl Cursor {
    /// A query is cut part-way and resumes inside it.
    pub fn is_mid(&self) -> bool {
        self.cell != 0 || self.next != 0
    }

    /// The pass moves on past node `id`: the rest of its cut query is not given.
    fn past(id: u64) -> Cursor {
        Cursor { id: id.wrapping_add(1), cell: 0, next: 0 }
    }
}

/// The cells a burning node's neighbour query covers: its box grown by the reach, and by the
/// rounding margin that makes every node within the reach one of their entries
/// ([`crate::grid::reach_box`]).
pub fn query_box(n: &Node, config: &Config) -> ([i32; 3], [i32; 3]) {
    reach_box(n.center, n.half, config.reach_m, config.cell_m)
}

/// Where a box would be met in a query over `lo..=hi`: the query's cell it is counted in (in x,
/// y, z order) and its id; `None` if it lies in none of the query's cells.
fn query_key(lo: [i32; 3], hi: [i32; 3], center: Vec3, half: Vec3, id: u64, cell: f32) -> Option<(u64, u64)> {
    let (blo, bhi) = cell_box(center - half, center + half, cell);
    if (0..3).any(|a| bhi[a] < lo[a] || blo[a] > hi[a]) {
        return None;
    }
    let f = [0usize, 1, 2].map(|a| i64::from(blo[a].max(lo[a])) - i64::from(lo[a]));
    let (ny, nz) = (i64::from(hi[1]) - i64::from(lo[1]) + 1, i64::from(hi[2]) - i64::from(lo[2]) + 1);
    Some((((f[0] * ny + f[1]) * nz + f[2]) as u64, id))
}

/// What a cut query's pass has looked at: its node's query cells and box, and how far it got.
struct CutView {
    lo: [i32; 3],
    hi: [i32; 3],
    center: Vec3,
    half: Vec3,
    /// The cursor's cell and next id.
    at: (u64, u64),
    /// The cut node moved during the pass.
    moved: bool,
    cell: f32,
    reach: f32,
}

impl CutView {
    /// Whether a node at this place lies where the pass has been and could have given it heat:
    /// counted in a query cell before the cursor's (or in it, at a lower id than the next) and,
    /// unless the cut node moved during the pass, within its reach by the heating's own test
    /// (`box_gap` at most the reach). The pass gives such a node its heat when it looks there,
    /// so a node that has stayed in such a place since was given it; one in any other place
    /// was not. (A node of a phase that takes no heat, burning, is counted as given when it was
    /// there: the safe side.)
    fn behind(&self, id: u64, center: Vec3, half: Vec3) -> bool {
        query_key(self.lo, self.hi, center, half, id, self.cell).is_some_and(|k| k < self.at)
            && (self.moved || box_gap(self.center, self.half, center, half) <= self.reach)
    }
}

/// A node as the caller gives it. Unset state starts from the material.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeDesc {
    pub id: u64,
    pub material: u16,
    pub center: Vec3,
    pub half: Vec3,
    pub fuel_s: Option<f32>,
    pub heat: Option<f32>,
    pub wet: Option<f32>,
}

impl NodeDesc {
    pub fn new(id: u64, material: u16, center: Vec3, half: Vec3) -> NodeDesc {
        NodeDesc { id, material, center, half, fuel_s: None, heat: None, wet: None }
    }

    pub fn fuel(mut self, s: f32) -> NodeDesc {
        self.fuel_s = Some(s);
        self
    }

    pub fn heat(mut self, h: f32) -> NodeDesc {
        self.heat = Some(h);
        self
    }

    pub fn wet(mut self, w: f32) -> NodeDesc {
        self.wet = Some(w);
        self
    }
}

/// What a batch of nodes came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddReport {
    pub added: u32,
    /// Left out because the node limit was reached (the highest ids of the batch).
    pub left_out: u32,
    /// The node limit.
    pub limit: u32,
}

/// What an act does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActKind {
    /// Raise heat to `amount` (0..1]; wetness takes it first.
    Ignite,
    /// Take `amount` (0..2] of heat away.
    Chill,
    /// Add `amount` (0..1] of wetness.
    Wet,
}

impl ActKind {
    pub fn name(self) -> &'static str {
        match self {
            ActKind::Ignite => "ignite",
            ActKind::Chill => "chill",
            ActKind::Wet => "wet",
        }
    }
}

/// Which nodes an act reaches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Node(u64),
    /// Every node whose box comes within `radius` of `at`.
    Sphere { at: Vec3, radius: f32 },
}

/// A one-shot act, applied at once; what it starts shows at the next spread step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Act {
    pub kind: ActKind,
    pub target: Target,
    pub amount: f32,
}

/// What an act reached and what it cost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActReport {
    pub nodes: u32,
    /// Cell lookups and entries or nodes looked at: at most twice the node count, plus one.
    pub work: u32,
    /// The grid was out of date (nodes added, removed or moved into other cells since the last
    /// spread step), so every node was looked at once instead: an act never updates the grid.
    pub scanned: bool,
}

impl ActReport {
    /// The work and one update a node reached: at most three times the node count, plus one.
    pub fn ops(&self) -> u64 {
        u64::from(self.work) + u64::from(self.nodes)
    }
}

/// What happened to a node, told to the rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EventKind {
    Ignited = 0,
    Burnt = 1,
    Extinguished = 2,
    Frozen = 3,
    Thawed = 4,
}

pub const EVENT_KINDS: [EventKind; 5] =
    [EventKind::Ignited, EventKind::Burnt, EventKind::Extinguished, EventKind::Frozen, EventKind::Thawed];

impl EventKind {
    /// The event's name for modules (`element.ignited`).
    pub fn name(self) -> &'static str {
        match self {
            EventKind::Ignited => "element.ignited",
            EventKind::Burnt => "element.burnt",
            EventKind::Extinguished => "element.extinguished",
            EventKind::Frozen => "element.frozen",
            EventKind::Thawed => "element.thawed",
        }
    }
}

/// What put a fire out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Cold = 1,
    Wet = 2,
}

impl Cause {
    pub fn name(self) -> &'static str {
        match self {
            Cause::Cold => "cold",
            Cause::Wet => "wet",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub tick: u64,
    pub kind: EventKind,
    pub id: u64,
    pub at: Vec3,
    /// For `Extinguished`: why.
    pub by: Option<Cause>,
}

impl Event {
    pub fn to_json(&self) -> Json {
        let mut f = vec![
            ("event", Json::from(self.kind.name())),
            ("tick", Json::from(self.tick)),
            ("id", Json::from(self.id)),
            ("at", Json::arr([Json::from(self.at.x), Json::from(self.at.y), Json::from(self.at.z)])),
        ];
        if let Some(by) = self.by {
            f.push(("by", Json::from(by.name())));
        }
        Json::obj(f)
    }
}

/// Events waiting to be taken: in tick order; within a step by node id, then kind. At most
/// [`MAX_EVENTS_PER_KIND`] of a kind are named; the rest are counted in `unnamed`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Events {
    pub list: Vec<Event>,
    /// Per [`EventKind`] (by its number): events past the cap.
    pub unnamed: [u32; 5],
    /// Per kind: how many of `list` (kept with it, so a push costs one step, not a count).
    pub(crate) named: [u32; 5],
}

impl Events {
    pub(crate) fn push(&mut self, e: Event) {
        let k = e.kind as usize;
        if (self.named[k] as usize) < MAX_EVENTS_PER_KIND {
            self.named[k] += 1;
            self.list.push(e);
        } else {
            self.unnamed[k] = self.unnamed[k].saturating_add(1);
        }
    }

    /// Named and counted, per kind.
    pub fn count(&self, kind: EventKind) -> u64 {
        u64::from(self.named[kind as usize]) + u64::from(self.unnamed[kind as usize])
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty() && self.unnamed.iter().all(|&u| u == 0)
    }

    /// Empties it, keeping its memory.
    pub fn clear(&mut self) {
        self.list.clear();
        self.unnamed = [0; 5];
        self.named = [0; 5];
    }
}

/// What the last tick did and cost. Work is counted in cell lookups plus neighbour checks
/// (each a few comparisons and, past the box test, one square root); node updates are one each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StepReport {
    pub tick: u64,
    /// A spread step ran this tick (else nothing moved).
    pub spread: bool,
    pub nodes: u32,
    pub burning: u32,
    /// Burning nodes whose neighbours were heated this step.
    pub processed: u32,
    /// Burning nodes that gave no heat this step because the work budget was spent (their turn
    /// comes first at the next step).
    pub deferred: u32,
    /// Burning nodes whose query the budget cut short (it resumes at the next step).
    pub truncated: u32,
    /// Nodes ready to catch that waited for the burning limit.
    pub waiting: u32,
    /// Nodes ready to catch, put in order (longest waiting first) to choose which catch.
    pub ordered: u32,
    /// Embers thrown and landed whole.
    pub embers: u32,
    /// Embers thrown that the rest of the work budget could not land whole (not given).
    pub embers_dropped: u32,
    /// Cells looked up.
    pub cells: u32,
    /// Work spent finding cells: each lookup is [`lookup_cost`] (its two binary searches over the
    /// grid), and resuming inside a cell its binary search.
    pub lookups: u32,
    /// Work spent on neighbours: one a neighbour.
    pub checks: u32,
    /// `lookups + checks`: never above the work limit.
    pub work: u32,
    /// One per node (heat, phase, relaxation).
    pub node_updates: u32,
    /// The sorts of the step, counted as sorts ([`crate::grid::sort_ops`]): the ready nodes, and
    /// the step's events.
    pub sort_ops: u64,
    pub grid_updated: bool,
    pub grid_entries: u32,
    /// The grid brought up to date ([`crate::grid::update_ops`]); 0 when nothing was added,
    /// removed or moved into other cells.
    pub grid_ops: u64,
    /// A resumed query's skip list marked and unmarked (at most [`MAX_SKIP`] binary searches
    /// each way).
    pub skip_ops: u64,
    pub events: u32,
    /// Operations of the calls made since the last tick (adds, removes, moves and acts), so that
    /// `ops() + calls_ops` is everything the tick cost.
    pub calls_ops: u64,
}

impl StepReport {
    /// Node updates, the sorts, the work and the grid's update: never above
    /// [`crate::config::WorstCase::ops_per_step`] plus [`crate::config::WorstCase::grid_ops`]
    /// (and the grid's part is what [`Elementa::pending_grid_ops`] said before the step).
    pub fn ops(&self) -> u64 {
        u64::from(self.node_updates) + self.sort_ops + u64::from(self.work) + self.grid_ops + self.skip_ops
    }
}

/// Elementa's whole state for one world.
#[derive(Clone, Debug)]
pub struct Elementa {
    pub(crate) config: Config,
    pub(crate) tick_hz: u32,
    pub(crate) every: u32,
    pub(crate) tick: u64,
    /// The run's key for embers, drawn once from the seed: an ember's chance and range are a
    /// hash of this key, the node's id and the tick, so they never depend on which other nodes
    /// the work budget reached first.
    pub(crate) ember_key: u64,
    /// Sorted by id.
    pub(crate) nodes: Vec<Node>,
    /// The wrapping sum of [`node_hash`] over every node, kept as nodes are added, changed and
    /// removed, so that [`Elementa::hash`] never walks the nodes ([`Elementa::hash_full`] does).
    pub(crate) node_sum: u64,
    /// Nodes by phase (by `Phase as usize`: intact, burning, burnt, frozen), kept as they change.
    pub(crate) phase_count: [u32; 4],
    /// The most cells a node added or moved since the grid's last update covers (with the grid's
    /// own most, a bound on what any changed node makes: [`Elementa::pending_grid_ops_bound`]).
    pub(crate) most_new: u64,
    /// Ids of nodes the next spread step must look at (any order, maybe twice): those added or
    /// acted on since the last step, and those the last step left unsettled (burning, waiting
    /// for the burning limit, or still changing). Every other node is *at rest*: a step without
    /// heat given to it leaves it the same to the bit (its phase, readiness and relaxing read
    /// only the node, its material and the ambient), so a spread step looks at what burns and
    /// what that reaches, never at everything tracked. Not state: a run, a load and a prediction
    /// reach the same nodes whatever this holds; it only says which nodes can be skipped.
    stir: Vec<u64>,
    /// Every node must be looked at by the next spread step (after a load, a new ambient, or more
    /// stirred ids than nodes).
    stir_all: bool,
    pub(crate) wind: Vec3,
    pub(crate) ambient: f32,
    /// Where the next spread step starts giving heat.
    pub(crate) cursor: Cursor,
    /// While a query is cut part-way: the ids (sorted) of nodes its pass has given heat to that
    /// have since moved where the pass has still to look (ahead of the cut, or out of its
    /// reach), or gone; its rest skips them, so none is heated twice in the pass
    /// ([`Elementa::move_node`]).
    pub(crate) skip: Vec<u64>,
    /// While a query is cut part-way: the ids (sorted) of nodes its pass has not given heat to
    /// that have since come (moved or been added) where it has already looked, within its reach;
    /// so that, if one goes ahead of the cut again, it is still given its heat once.
    pub(crate) missed: Vec<u64>,
    /// The cut node moved (within its query's cells) during the pass: from then on, "where the
    /// pass could have given heat" is every place it has looked, not only within its reach.
    pub(crate) cut_moved: bool,
    /// The skip list as a mark by node index, made at a spread step that resumes a cut query.
    skip_mask: Vec<bool>,
    /// Nodes refused or left out for the node limit, all told.
    pub(crate) refused: u64,
    pub(crate) acts: u32,
    pub(crate) events: Events,
    grid: Grid,
    changes: Changes,
    /// Operations of calls since the last tick.
    calls_ops: u64,
    // Buffers kept between steps and acts, so that neither allocates once warm.
    gain: Vec<f32>,
    queue: Vec<(u64, f32, u64, u32)>,
    step_events: Vec<Event>,
    hit: Vec<u32>,
    ranges: Vec<([i32; 3], usize, usize)>,
    /// The indices a spread step looks at (sorted), the nodes given heat at it, the looked-at
    /// nodes as they were before its phases, and the ids that burnt out at it.
    look: Vec<u32>,
    touched: Vec<u32>,
    before: Vec<Node>,
    burnt_ids: Vec<u64>,
    pub(crate) report: StepReport,
    /// (Tests only: steps as before settling was a rule, to show what it changes.)
    #[cfg(test)]
    unsettled: bool,
}

/// How much a neighbour's direction leans the heat it is given: downwind and upward more.
pub fn lean(wind: Vec3, from: Vec3, to: Vec3) -> f32 {
    let d = to - from;
    let len = d.length();
    let u = if len > 1.0e-6 { d * (1.0 / len) } else { Vec3::ZERO };
    (1.0 + K_WIND * wind.dot(u) + K_UP * u.y).max(W_MIN)
}

/// Heat a second a burning thing gives a neighbour `gap` metres away: falling off linearly to 0
/// at the reach, times the lean.
pub fn heat_rate(heat_out: f32, gap: f32, reach: f32, lean: f32) -> f32 {
    let f = if reach > 0.0 { 1.0 - gap / reach } else { 1.0 };
    heat_out * f * lean
}

/// Takes `q` of heat into a node: wetness takes it first (except in ice, whose water is held).
pub(crate) fn absorb(n: &mut Node, mut q: f32) {
    if q <= 0.0 {
        n.heat = (n.heat + q).max(-1.0);
        return;
    }
    if n.phase != Phase::Frozen && n.wet > 0.0 {
        let used = q.min(n.wet * LATENT);
        n.wet = (n.wet - used / LATENT).max(0.0);
        q -= used;
    }
    n.heat = (n.heat + q).min(1.0);
}

/// One step of time for a node's heat, fuel and wetness.
pub(crate) fn relax(n: &mut Node, m: &Material, ambient: f32, dt: f32) {
    if n.phase == Phase::Burning {
        n.fuel = (n.fuel - dt).max(0.0);
        n.heat += (m.flame - n.heat) * (FLAME_RATE * dt).min(1.0);
        n.wet = (n.wet - BURN_DRY * dt).max(m.quench).min(1.0);
    } else {
        n.heat += (ambient - n.heat) * (m.cool * dt).min(1.0);
        n.wet = (n.wet - dt * (DRY_BASE + DRY_HOT * n.heat.max(0.0))).max(m.quench).min(1.0);
    }
}

/// After a step's cooling, a node that cools, was given no heat and neither burns nor waits to
/// catch comes to the ambient once within [`SETTLE_HEAT`] of it, unless a threshold of its material
/// lies between (or on) its heat and the ambient.
#[inline]
pub(crate) fn settle(n: &mut Node, m: &Material, ambient: f32) {
    if m.cool <= 0.0 || n.phase == Phase::Burning || n.ready_at != NOT_READY || (n.heat - ambient).abs() > SETTLE_HEAT {
        return;
    }
    let (lo, hi) = if n.heat < ambient { (n.heat, ambient) } else { (ambient, n.heat) };
    let between = |t: f32| lo <= t && t <= hi;
    let thresholds = [m.ignite, m.freeze, m.freeze.map(|f| f + THAW_MARGIN)];
    if thresholds.iter().flatten().any(|t| between(*t)) {
        return;
    }
    n.heat = ambient;
}

/// The cells a node's box covers in a grid of `cell` metres.
pub(crate) fn cells_in_box(n: &Node, cell: f32) -> u64 {
    let (lo, hi) = node_cells(n, cell);
    cells_in(lo, hi)
}

/// One node's share of [`Elementa::hash`]: every field of it, by its exact bits, through the
/// stable hasher, which ends in a full 64-bit avalanche. The shares are summed (wrapping), so the
/// sum does not depend on the order nodes came in or changed, only on which nodes there are and
/// what each is: the same state reached by a run, a load or a prediction sums the same.
///
/// Why the sum is no weaker than the ordered hash it replaced, for what it guards (a desync, or
/// a save that differs by accident): two different sets of nodes differ in at least one share
/// (ids are unique, and every field is in the share), and with shares that behave as independent
/// uniform 64-bit values two different sums agree with probability 2^-64, as two different inputs
/// of the ordered 64-bit hash did. A sum is weaker only against states chosen to collide (it is
/// linear), which nothing here faces: it checks that two runs agree, it defends against no one.
pub fn node_hash(n: &Node) -> u64 {
    let mut h = StableHasher::with_seed(0x6e6f_6465_7375_6d00);
    h.write_u64(n.id);
    h.write_u32(u32::from(n.material));
    for v in [n.center.x, n.center.y, n.center.z, n.half.x, n.half.y, n.half.z, n.heat, n.fuel, n.wet] {
        h.write_f32(v);
    }
    h.write_u8(n.phase as u8);
    h.write_u64(n.since);
    h.write_u64(n.ready_at);
    h.finish()
}

/// `sum` with node `old`'s share replaced by `new`'s, hashing only when the node changed.
#[inline]
fn resum(sum: u64, old: &Node, new: &Node) -> u64 {
    if same_bits(old, new) {
        return sum;
    }
    sum.wrapping_sub(node_hash(old)).wrapping_add(node_hash(new))
}

/// Whether two nodes are the same to the bit (floats by their bits, as the hash reads them).
#[inline]
fn same_bits(a: &Node, b: &Node) -> bool {
    let f = |n: &Node| [n.center.x, n.center.y, n.center.z, n.half.x, n.half.y, n.half.z, n.heat, n.fuel, n.wet].map(f32::to_bits);
    a.id == b.id && a.material == b.material && a.phase == b.phase && a.since == b.since && a.ready_at == b.ready_at && f(a) == f(b)
}

/// Whether an intact node is ready to catch.
pub(crate) fn ready(n: &Node, m: &Material) -> bool {
    match m.ignite {
        Some(ig) => n.phase == Phase::Intact && n.fuel > 0.0 && n.heat >= ig && n.wet <= WET_BLOCK,
        None => false,
    }
}

fn finite3(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

/// The checks a node's box must pass, from a call or a save.
pub(crate) fn check_box(config: &Config, id: u64, center: Vec3, half: Vec3) -> Result<(), ElementaError> {
    let lim = f64::from(MAX_COORD);
    for (axis, c) in [("x", center.x), ("y", center.y), ("z", center.z)] {
        if !c.is_finite() || c.abs() > MAX_COORD {
            return Err(ElementaError::range(&format!("node {id} center.{axis}"), f64::from(c), -lim, lim).with("id", id));
        }
    }
    for (axis, h) in [("x", half.x), ("y", half.y), ("z", half.z)] {
        if !h.is_finite() || !(0.0..=MAX_HALF).contains(&h) {
            return Err(ElementaError::range(&format!("node {id} half.{axis}"), f64::from(h), 0.0, f64::from(MAX_HALF)).with("id", id));
        }
    }
    let (lo, hi) = cell_box(center - half, center + half, config.cell_m);
    let cells = cells_in(lo, hi);
    if cells > u64::from(MAX_NODE_CELLS) {
        return Err(ElementaError::new(
            "too_large",
            format!(
                "node {id} is {} x {} x {} m and covers {cells} cells of {} m; at most {MAX_NODE_CELLS}: give it as several nodes, or a larger cell_m",
                half.x * 2.0,
                half.y * 2.0,
                half.z * 2.0,
                config.cell_m
            ),
        )
        .with("id", id)
        .with("cells", cells)
        .with("max", MAX_NODE_CELLS)
        .with("cell_m", config.cell_m));
    }
    Ok(())
}

impl Elementa {
    /// A new, empty simulation. `tick_hz` is the engine's tick rate: a whole multiple of the
    /// config's `spread_hz`. `seed` names the run's stream (embers).
    pub fn new(config: Config, tick_hz: u32, seed: u64) -> Result<Elementa, ElementaError> {
        config.validate()?;
        let every = check_rate(&config, tick_hz)?;
        Ok(Elementa {
            config,
            tick_hz,
            every,
            tick: 0,
            ember_key: Rng::named(seed, "elementa").next_u64(),
            nodes: Vec::new(),
            node_sum: 0,
            phase_count: [0; 4],
            most_new: 0,
            stir: Vec::new(),
            stir_all: false,
            wind: Vec3::ZERO,
            ambient: 0.0,
            cursor: Cursor::default(),
            skip: Vec::new(),
            missed: Vec::new(),
            cut_moved: false,
            skip_mask: Vec::new(),
            refused: 0,
            acts: 0,
            events: Events { list: Vec::with_capacity(MAX_EVENTS_PER_KIND * EVENT_KINDS.len()), ..Events::default() },
            grid: Grid::default(),
            changes: Changes::default(),
            calls_ops: 0,
            gain: Vec::new(),
            queue: Vec::new(),
            step_events: Vec::new(),
            hit: Vec::new(),
            ranges: Vec::new(),
            look: Vec::new(),
            touched: Vec::new(),
            before: Vec::new(),
            burnt_ids: Vec::new(),
            report: StepReport::default(),
            #[cfg(test)]
            unsettled: false,
        })
    }

    /// Whether a step settles nodes near the ambient ([`SETTLE_HEAT`]): always, but in the
    /// crate's own tests that show what the rule changes.
    #[inline]
    fn settling(&self) -> bool {
        #[cfg(test)]
        {
            !self.unsettled
        }
        #[cfg(not(test))]
        {
            true
        }
    }

    /// Room in the step's and the acts' buffers for every node, so that a step or an act never
    /// allocates for the number of nodes (only adding does). Past [`ROOM_AT_ONCE`] nodes, the
    /// nodes and every buffer are made for the node limit at once: growing them by doubling copied
    /// everything held at each power of two, one tick in a walk of the world (4.6 ms at 32,768 nodes
    /// measured from outside, where the others took 0.4), and the limit is at most
    /// [`crate::config::MAX_NODES`], about 10 MB of buffers.
    fn reserve(&mut self) {
        let n = self.nodes.len();
        let n = if n > ROOM_AT_ONCE { n.max(self.config.limits.nodes as usize) } else { n };
        let grow = |v: usize, want: usize| want.saturating_sub(v);
        self.nodes.reserve(grow(self.nodes.len(), n));
        // (The grid's list of changes holds up to one id a node before it says "everything".)
        self.changes.ids.reserve(grow(self.changes.ids.len(), n + 1));
        self.gain.reserve(grow(self.gain.len(), n));
        self.queue.reserve(grow(self.queue.len(), n));
        self.step_events.reserve(grow(self.step_events.len(), 2 * n));
        self.hit.reserve(grow(self.hit.len(), n));
        self.ranges.reserve(grow(self.ranges.len(), n));
        self.skip_mask.reserve(grow(self.skip_mask.len(), n));
        self.stir.reserve(grow(self.stir.len(), n + 1));
        self.look.reserve(grow(self.look.len(), n));
        self.touched.reserve(grow(self.touched.len(), n));
        self.before.reserve(grow(self.before.len(), n));
        self.burnt_ids.reserve(grow(self.burnt_ids.len(), n));
        self.skip.reserve(MAX_SKIP.saturating_sub(self.skip.len()));
        self.missed.reserve(MAX_SKIP.saturating_sub(self.missed.len()));
    }

    /// The capacities of every buffer a step or an act uses (a test holds that a warm state's
    /// do not grow).
    pub fn capacities(&self) -> Vec<usize> {
        let mut c = vec![
            self.nodes.capacity(),
            self.gain.capacity(),
            self.queue.capacity(),
            self.step_events.capacity(),
            self.hit.capacity(),
            self.ranges.capacity(),
            self.skip.capacity(),
            self.missed.capacity(),
            self.skip_mask.capacity(),
            self.stir.capacity(),
            self.look.capacity(),
            self.before.capacity(),
            self.burnt_ids.capacity(),
        ];
        c.extend(self.grid.capacities());
        c.push(self.changes.ids.capacity());
        c.push(self.events.list.capacity());
        c
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn tick_hz(&self) -> u32 {
        self.tick_hz
    }

    /// Ticks between two spread steps.
    pub fn ticks_per_step(&self) -> u32 {
        self.every
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn node(&self, id: u64) -> Option<&Node> {
        self.nodes.binary_search_by_key(&id, |n| n.id).ok().map(|i| &self.nodes[i])
    }

    pub fn wind(&self) -> Vec3 {
        self.wind
    }

    pub fn ambient(&self) -> f32 {
        self.ambient
    }

    /// Nodes refused or left out for the node limit, all told.
    pub fn refused(&self) -> u64 {
        self.refused
    }

    /// Nodes by phase: intact, burning, burnt, frozen (kept as they change, never counted).
    pub fn phase_counts(&self) -> [u32; 4] {
        self.phase_count
    }

    /// [`Elementa::phase_counts`] counted afresh (a pass over every node): what the kept counts
    /// must give (tests hold the two together).
    pub fn phase_counts_full(&self) -> [u32; 4] {
        let mut c = [0u32; 4];
        for n in &self.nodes {
            c[n.phase as usize] += 1;
        }
        c
    }

    pub fn burning(&self) -> u32 {
        self.nodes.iter().filter(|n| n.phase == Phase::Burning).count() as u32
    }

    /// Where the next spread step starts giving heat.
    pub fn cursor(&self) -> Cursor {
        self.cursor
    }

    pub fn last_report(&self) -> &StepReport {
        &self.report
    }

    /// Events since they were last taken (the engine takes them each tick, for the next).
    pub fn take_events(&mut self) -> Events {
        std::mem::take(&mut self.events)
    }

    /// Events since they were last taken, copied into `into` (emptied first; at most 320 named),
    /// this state keeping its own memory: taking events every tick this way allocates nothing
    /// once both are warm.
    pub fn swap_events(&mut self, into: &mut Events) {
        into.clear();
        into.list.extend_from_slice(&self.events.list);
        into.unnamed = self.events.unnamed;
        into.named = self.events.named;
        self.events.clear();
    }

    pub fn events(&self) -> &Events {
        &self.events
    }

    fn make(&self, d: &NodeDesc) -> Result<Node, ElementaError> {
        let m = self.config.materials.get(usize::from(d.material)).ok_or_else(|| {
            ElementaError::new("unknown_material", format!("node {} names material {}; there are {}", d.id, d.material, self.config.materials.len()))
                .with("id", d.id)
                .with("material", u32::from(d.material))
        })?;
        check_box(&self.config, d.id, d.center, d.half)?;
        let field = |name: &str, v: Option<f32>, min: f32, max: f32| -> Result<Option<f32>, ElementaError> {
            match v {
                Some(x) if !x.is_finite() || x < min || x > max => {
                    Err(ElementaError::range(&format!("node {} {name}", d.id), f64::from(x), f64::from(min), f64::from(max)).with("id", d.id))
                }
                _ => Ok(v),
            }
        };
        let fuel = field("fuel_s", d.fuel_s, 0.0, MAX_FUEL_S)?;
        let heat = field("heat", d.heat, -1.0, 1.0)?.unwrap_or(m.start_heat);
        let wet = field("wet", d.wet, 0.0, 1.0)?.unwrap_or(0.0).max(m.quench);
        let fuel = if m.ignite.is_some() { fuel.unwrap_or(m.burn_s) } else { 0.0 };
        let phase = match m.freeze {
            Some(f) if heat <= f => Phase::Frozen,
            _ => Phase::Intact,
        };
        Ok(Node { id: d.id, material: d.material, center: d.center, half: d.half, heat, fuel, wet, phase, since: self.tick, ready_at: NOT_READY })
    }

    /// The most a single add, remove or move costs, in ops, at `n` nodes: a binary search, the
    /// node list shifted by one place, and (while a query is cut) the cut node found and each of
    /// the pass's two lists (at most [`MAX_SKIP`] ids each) searched and shifted.
    pub fn call_ops(n: u64) -> u64 {
        n + 3 * log2_ceil(n + 1) + 2 + 2 * (log2_ceil(MAX_SKIP as u64 + 1) + MAX_SKIP as u64)
    }

    /// Tracks one node. Refused, with the number, when the node limit is reached. Costs at most
    /// [`Elementa::call_ops`]; the grid takes it in at the next spread step.
    pub fn add(&mut self, d: NodeDesc) -> Result<(), ElementaError> {
        let node = self.make(&d)?;
        let n = self.nodes.len() as u64;
        self.calls_ops += log2_ceil(n + 1) + 1;
        let at = match self.nodes.binary_search_by_key(&d.id, |n| n.id) {
            Ok(_) => return Err(ElementaError::new("duplicate", format!("node {} is already tracked", d.id)).with("id", d.id)),
            Err(at) => at,
        };
        let max = self.config.limits.nodes;
        if self.nodes.len() >= max as usize {
            self.refused = self.refused.saturating_add(1);
            return Err(ElementaError::limit(
                "nodes",
                u64::from(max),
                self.nodes.len() as u64 + 1,
                format!("{max} nodes are tracked already, the limit; node {} is left out", d.id),
            )
            .with("id", d.id));
        }
        self.calls_ops += n - at as u64;
        self.note_change(d.id, None, Some((d.center, d.half)));
        self.node_sum = self.node_sum.wrapping_add(node_hash(&node));
        self.phase_count[node.phase as usize] += 1;
        self.most_new = self.most_new.max(self.cells_of(&node));
        self.nodes.insert(at, node);
        self.changes.push(d.id, self.nodes.len());
        self.stir_id(d.id);
        self.reserve();
        Ok(())
    }

    /// The next spread step looks at node `id` (it is new, or something changed it). Past as
    /// many stirred ids as nodes, it looks at every node instead, so this list never outgrows
    /// the nodes however often a node is stirred between two steps.
    fn stir_id(&mut self, id: u64) {
        if self.stir_all {
            return;
        }
        if self.stir.len() > self.nodes.len() {
            self.stir_everything();
            return;
        }
        self.stir.push(id);
    }

    fn stir_everything(&mut self) {
        self.stir_all = true;
        self.stir.clear();
    }

    /// How many nodes the next spread step will look at, at most (every node when it must look
    /// at all of them): what burns, waits or is still settling, and what was added or acted on.
    pub fn stirred(&self) -> usize {
        if self.stir_all {
            self.nodes.len()
        } else {
            self.stir.len().min(self.nodes.len())
        }
    }

    /// What [`Elementa::add_many`] of `m` nodes costs at most, in ops, at `n` nodes tracked:
    /// each made, sorted, looked up, and merged into the list; and, while a query is cut, the cut
    /// node found, each new node looked for in the pass's two lists, and both lists walked once.
    pub fn add_many_ops(n: u64, m: u64) -> u64 {
        let lists = log2_ceil(n + 1) + 1 + m * (2 * log2_ceil(MAX_SKIP as u64 + 1) + 1) + 2 * (MAX_SKIP as u64 + m);
        m + sort_ops(m) + m * (log2_ceil(n + 1) + 1) + n + m + lists
    }

    /// Tracks many nodes at once (one sort of the batch and one merge, not one insertion each).
    /// Every node is checked before any is added; past the node limit the highest ids are left
    /// out and counted. Costs at most [`Elementa::add_many_ops`].
    pub fn add_many(&mut self, descs: &[NodeDesc]) -> Result<AddReport, ElementaError> {
        let (n, m) = (self.nodes.len() as u64, descs.len() as u64);
        self.calls_ops += Elementa::add_many_ops(n, m);
        let mut made = descs.iter().map(|d| self.make(d)).collect::<Result<Vec<Node>, ElementaError>>()?;
        made.sort_by_key(|n| n.id);
        for (i, n) in made.iter().enumerate() {
            if (i > 0 && made[i - 1].id == n.id) || self.node(n.id).is_some() {
                return Err(ElementaError::new("duplicate", format!("node {} is given twice or already tracked", n.id)).with("id", n.id));
            }
        }
        let max = self.config.limits.nodes as usize;
        let room = max.saturating_sub(self.nodes.len());
        let left_out = made.len().saturating_sub(room);
        made.truncate(room);
        self.refused = self.refused.saturating_add(left_out as u64);
        let added = made.len() as u32;
        self.note_added(&made);
        for n in &made {
            self.node_sum = self.node_sum.wrapping_add(node_hash(n));
            self.phase_count[n.phase as usize] += 1;
            self.most_new = self.most_new.max(cells_in_box(n, self.config.cell_m));
        }
        let cap = self.nodes.len() + made.len();
        for d in &made {
            self.changes.push(d.id, cap);
            self.stir_id(d.id);
        }
        // Both lists are sorted by id, and no id is in both: one merge, in place from the back,
        // so that only the nodes above the lowest new id move (none when the new come after
        // every node, as a walk of the world by id adds them).
        let old_len = self.nodes.len();
        let first = made.first().map_or(old_len, |d| self.nodes.partition_point(|x| x.id < d.id));
        if let Some(&last) = made.last() {
            self.nodes.resize(cap, last);
        }
        let (mut i, mut k) = (old_len, cap);
        for d in made.into_iter().rev() {
            while i > first && self.nodes[i - 1].id > d.id {
                self.nodes[k - 1] = self.nodes[i - 1];
                i -= 1;
                k -= 1;
            }
            self.nodes[k - 1] = d;
            k -= 1;
        }
        self.reserve();
        Ok(AddReport { added, left_out: left_out as u32, limit: max as u32 })
    }

    /// Stops tracking a node; `false` if it was not tracked. Costs at most
    /// [`Elementa::call_ops`]; the grid lets it go at the next spread step. If the work budget had
    /// cut this node's own query, the rest of that query is not given. If it cut another's whose
    /// pass had given this node heat, the node goes on the pass's skip list, so that added again
    /// ahead of the resume point it is not heated twice in that pass ([`Elementa::move_node`]).
    pub fn remove(&mut self, id: u64) -> bool {
        let n = self.nodes.len() as u64;
        self.calls_ops += log2_ceil(n + 1) + 1;
        match self.nodes.binary_search_by_key(&id, |n| n.id) {
            Ok(i) => {
                self.calls_ops += n - i as u64;
                let (c, h) = (self.nodes[i].center, self.nodes[i].half);
                self.note_change(id, Some((c, h)), None);
                let gone = self.nodes.remove(i);
                self.node_sum = self.node_sum.wrapping_sub(node_hash(&gone));
                self.phase_count[gone.phase as usize] -= 1;
                if gone.phase == Phase::Burning {
                    self.report.burning = self.report.burning.saturating_sub(1);
                }
                self.changes.push(id, self.nodes.len());
                true
            }
            Err(_) => false,
        }
    }

    /// What [`Elementa::remove_many`] of `m` ids costs at most at `n` nodes: each looked up and
    /// noted as a single remove is (its search and the cut pass's two lists), and one pass over
    /// the nodes (where `m` single removes would shift the list `m` times).
    pub fn remove_many_ops(n: u64, m: u64) -> u64 {
        n + m * (Elementa::call_ops(n) - n)
    }

    /// Stops tracking every node of `ids` (any order; ids not tracked, or given twice, are left
    /// alone); how many went. The same as removing each by [`Elementa::remove`] in ascending id
    /// order, in one pass over the node list: costs at most [`Elementa::remove_many_ops`].
    pub fn remove_many(&mut self, ids: &[u64]) -> u32 {
        let n = self.nodes.len();
        // Each id's search and the one pass here; each note counts its own part (as a single
        // remove's does), so that the whole is within [`Elementa::remove_many_ops`].
        self.calls_ops += n as u64 + ids.len() as u64 * (log2_ceil(n as u64 + 1) + 1);
        let mut at: Vec<usize> = ids.iter().filter_map(|id| self.nodes.binary_search_by_key(id, |x| x.id).ok()).collect();
        at.sort_unstable();
        at.dedup();
        if at.is_empty() {
            return 0;
        }
        let mut mask = std::mem::take(&mut self.skip_mask);
        mask.clear();
        mask.resize(n, false);
        for (k, &i) in at.iter().enumerate() {
            let (id, c, h) = (self.nodes[i].id, self.nodes[i].center, self.nodes[i].half);
            // As a single remove: noted while the others are still listed (nothing a note reads
            // depends on them), and the change counted at the length the list has after it.
            self.note_change(id, Some((c, h)), None);
            self.node_sum = self.node_sum.wrapping_sub(node_hash(&self.nodes[i]));
            self.phase_count[self.nodes[i].phase as usize] -= 1;
            mask[i] = true;
            if self.nodes[i].phase == Phase::Burning {
                self.report.burning = self.report.burning.saturating_sub(1);
            }
            self.changes.push(id, n - k - 1);
        }
        let mut k = 0;
        self.nodes.retain(|_| {
            k += 1;
            !mask[k - 1]
        });
        mask.clear();
        self.skip_mask = mask;
        at.len() as u32
    }

    /// The ids of the nodes that burnt out at the step just run, in id order: every one, however
    /// many (a step's events name at most [`MAX_EVENTS_PER_KIND`] of a kind and count the rest).
    /// None when this tick ran no spread step. A search for each node the step burnt out (it
    /// kept their ids), never a pass over the nodes; one removed since is not named.
    pub fn burnt_now(&self) -> impl Iterator<Item = u64> + '_ {
        let stepped = self.report.spread && self.report.tick == self.tick;
        let ids = if stepped { &self.burnt_ids[..] } else { &[] };
        ids.iter().copied().filter(move |&id| self.node(id).is_some_and(|n| n.phase == Phase::Burnt && n.since == self.tick))
    }

    /// What the cut query's pass has looked at, to tell where it has been; `None` with no cut.
    fn cut_view(&self) -> Option<CutView> {
        if !self.cursor.is_mid() {
            return None;
        }
        let s = self.nodes.binary_search_by_key(&self.cursor.id, |n| n.id).ok()?;
        let cut = &self.nodes[s];
        let (lo, hi) = query_box(cut, &self.config);
        Some(CutView {
            lo,
            hi,
            center: cut.center,
            half: cut.half,
            at: (u64::from(self.cursor.cell), self.cursor.next),
            moved: self.cut_moved,
            cell: self.config.cell_m,
            reach: self.config.reach_m,
        })
    }

    /// The cut query's rule for a node about to be added (`from` is `None`), moved, or removed
    /// (`to` is `None`). The cut node ends its query if it goes, or if its query's cells change.
    /// For any other node, whether the pass has given it heat is decided from the lists and its
    /// place before the change ([`CutView::behind`]: a node on neither list was given heat exactly
    /// when it lies where the pass has been and within its reach), and the lists are kept so that
    /// this stays true where it is now:
    /// - given heat, and now somewhere the pass may meet it again (ahead of the cut, out of its
    ///   reach, or gone): onto the skip list; back where the pass has been: off it;
    /// - not given heat, and now where the pass has been: onto the missed list (so it is not taken
    ///   for given); anywhere else: off it.
    ///
    /// So a move that changes nothing the pass would see (a passed node jiggling where it is, a
    /// node out of the reach) lists nothing. Either list full ends the query: the only way
    /// anything but its own node can end it.
    fn note_change(&mut self, id: u64, from: Option<(Vec3, Vec3)>, to: Option<(Vec3, Vec3)>) {
        if !self.cursor.is_mid() {
            return;
        }
        let n = self.nodes.len() as u64;
        self.calls_ops += log2_ceil(n + 1) + 1;
        let Some(v) = self.cut_view() else {
            return;
        };
        if self.cursor.id == id {
            let stays = to.is_some_and(|(c, h)| reach_box(c, h, v.reach, v.cell) == (v.lo, v.hi));
            if !stays {
                self.end_cut();
            } else if to != from {
                // Its reach is somewhere else now: what it gave before is told by place alone.
                self.cut_moved = true;
            }
            return;
        }
        let (sk, ms) = (self.skip.binary_search(&id), self.missed.binary_search(&id));
        self.calls_ops += log2_ceil(self.skip.len() as u64 + 1) + log2_ceil(self.missed.len() as u64 + 1);
        let given = match (sk, ms) {
            (Ok(_), _) => true,
            (_, Ok(_)) => false,
            _ => from.is_some_and(|(c, h)| v.behind(id, c, h)),
        };
        let behind = to.is_some_and(|(c, h)| v.behind(id, c, h));
        let (list, at, want) = if given { (&mut self.skip, sk, !behind) } else { (&mut self.missed, ms, behind) };
        match (at, want) {
            (Ok(k), false) => {
                self.calls_ops += (list.len() - k) as u64;
                list.remove(k);
            }
            (Err(k), true) => {
                if list.len() >= MAX_SKIP {
                    // More nodes than a list holds changed in one cut pass: the query ends.
                    self.end_cut();
                    return;
                }
                self.calls_ops += (list.len() - k) as u64;
                list.insert(k, id);
            }
            _ => {}
        }
    }

    /// [`Elementa::note_change`] for a batch of new nodes, sorted by id (none tracked before):
    /// each looked for in the lists, and each list walked once.
    fn note_added(&mut self, made: &[Node]) {
        let Some(v) = self.cut_view() else {
            return;
        };
        let (mut back, mut fresh) = (Vec::new(), Vec::new());
        for d in made {
            let listed = (self.skip.binary_search(&d.id), self.missed.binary_search(&d.id));
            match (v.behind(d.id, d.center, d.half), listed) {
                (true, (Ok(_), _)) => back.push(d.id),
                (true, (Err(_), Err(_))) => fresh.push(d.id),
                (false, (Err(_), Ok(_))) => back.push(d.id),
                _ => {}
            }
        }
        if self.missed.len() + fresh.len() > MAX_SKIP {
            self.end_cut();
            return;
        }
        // `back` holds skip ids now back where the pass has been, and missed ids (only in a
        // hand-made save) now not: off their lists. Both walks are in id order.
        for list in [&mut self.skip, &mut self.missed] {
            let mut g = 0;
            list.retain(|id| {
                while g < back.len() && back[g] < *id {
                    g += 1;
                }
                !(g < back.len() && back[g] == *id)
            });
        }
        let old = std::mem::replace(&mut self.missed, Vec::with_capacity(MAX_SKIP));
        let (mut a, mut b) = (old.into_iter().peekable(), fresh.into_iter().peekable());
        loop {
            let take_a = match (a.peek(), b.peek()) {
                (Some(x), Some(y)) => x < y,
                (Some(_), None) => true,
                (None, Some(_)) => false,
                (None, None) => break,
            };
            self.missed.extend(if take_a { a.next() } else { b.next() });
        }
    }

    /// The cut query ends here; the pass moves on to the next burning node.
    fn end_cut(&mut self) {
        self.cursor = Cursor::past(self.cursor.id);
        self.clear_cut();
    }

    /// The pass's lists are spent: its query ended or finished.
    fn clear_cut(&mut self) {
        self.skip.clear();
        self.missed.clear();
        self.cut_moved = false;
    }

    /// A node's entity moved or changed size. Costs at most [`Elementa::call_ops`]. A node that
    /// stays in the cells it covered changes nothing in the grid; one that moves into others is
    /// taken in at the next spread step.
    ///
    /// While the work budget has a query cut part-way: the cut node moving so that its query's
    /// cells change ends that query (the rest of its heat is not given, and the pass moves on);
    /// within them the query goes on. Any other node keeps what the pass gave it: a node given
    /// its heat is not heated again in the pass wherever it goes (the skip list), and one not
    /// given it is given it once if the pass still meets it, even after it was where the pass
    /// had been (the missed list). Only a node within the cut node's reach is ever listed (once
    /// the cut node has moved, any where the pass has been).
    pub fn move_node(&mut self, id: u64, center: Vec3, half: Vec3) -> Result<(), ElementaError> {
        check_box(&self.config, id, center, half)?;
        let n = self.nodes.len() as u64;
        self.calls_ops += log2_ceil(n + 1) + 1;
        let i = self.index(id)?;
        let (old_c, old_h) = (self.nodes[i].center, self.nodes[i].half);
        self.note_change(id, Some((old_c, old_h)), Some((center, half)));
        let before = node_cells(&self.nodes[i], self.config.cell_m);
        let old = node_hash(&self.nodes[i]);
        self.nodes[i].center = center;
        self.nodes[i].half = half;
        self.node_sum = self.node_sum.wrapping_sub(old).wrapping_add(node_hash(&self.nodes[i]));
        if node_cells(&self.nodes[i], self.config.cell_m) != before {
            self.changes.push(id, self.nodes.len());
            self.most_new = self.most_new.max(self.cells_of(&self.nodes[i]));
        }
        Ok(())
    }

    fn index(&self, id: u64) -> Result<usize, ElementaError> {
        self.nodes
            .binary_search_by_key(&id, |n| n.id)
            .map_err(|_| ElementaError::new("unknown_node", format!("node {id} is not tracked")).with("id", id))
    }

    /// The world's wind, m/s (`world_env.wind`: strength 1 is 4 m/s).
    pub fn set_wind(&mut self, v: Vec3) -> Result<(), ElementaError> {
        if !finite3(v) || v.length() > MAX_WIND {
            return Err(ElementaError::range("wind", f64::from(if finite3(v) { v.length() } else { f32::INFINITY }), 0.0, f64::from(MAX_WIND)));
        }
        self.wind = v;
        Ok(())
    }

    /// The heat things return to (−1..1): below 0 a winter, where water freezes.
    pub fn set_ambient(&mut self, h: f32) -> Result<(), ElementaError> {
        if !h.is_finite() || !(-1.0..=1.0).contains(&h) {
            return Err(ElementaError::range("ambient", f64::from(h), -1.0, 1.0));
        }
        if h.to_bits() != self.ambient.to_bits() {
            // Every node at rest rests at the old ambient: all of them settle again.
            self.stir_everything();
        }
        self.ambient = h;
        Ok(())
    }

    /// Brings the grid up to date now; its cost. A spread step does this itself when something
    /// burns (only burning nodes and their embers read the grid); acts read it when it is current.
    pub fn update_grid(&mut self) -> u64 {
        let ops = self.grid.update(&self.nodes, &mut self.changes, self.config.cell_m);
        if self.changes.is_empty() {
            self.most_new = 0;
        }
        ops
    }

    fn cells_of(&self, n: &Node) -> u64 {
        cells_in_box(n, self.config.cell_m)
    }

    /// At least [`Elementa::pending_grid_ops`], counted without a pass over the nodes or the grid
    /// (that one walks every node): what `elementa_info` says, as a bound.
    pub fn pending_grid_ops_bound(&self) -> u64 {
        let most = self.grid.most_cells().max(self.most_new);
        self.grid.pending_ops_bound(self.nodes.len() as u64, &self.changes, most)
    }

    /// How crowded the grid's cells are, as of its last update: how many cells hold so many
    /// entries that an ember can never land in one (it lands whole or not at all, and the work
    /// limit less the lookup is less than the entries), and the most entries in one cell. One
    /// pass over the entries.
    pub fn crowded_cells(&self) -> (u32, u32) {
        let work = (u64::from(self.config.limits.work)).saturating_sub(lookup_cost(self.grid.len() as u64)) as usize;
        let (mut crowded, mut most) = (0u32, 0u32);
        let all = self.grid.entries();
        let mut i = 0;
        while i < all.len() {
            let mut j = i + 1;
            while j < all.len() && all[j].cell == all[i].cell {
                j += 1;
            }
            crowded += u32::from(j - i > work);
            most = most.max((j - i) as u32);
            i = j;
        }
        (crowded, most)
    }

    /// After a load: the grid is made whole at the next spread step, and the buffers sized.
    pub(crate) fn mark_all_changed(&mut self) {
        self.changes.everything();
        self.stir_everything();
        self.reserve();
    }

    /// What bringing the grid up to date at the next spread step will cost (0 when it is up to
    /// date): said before it runs ([`crate::grid::update_ops`]).
    pub fn pending_grid_ops(&self) -> u64 {
        self.grid.pending_ops(&self.nodes, &self.changes, self.config.cell_m)
    }

    /// What a spread step's grid update costs, at most, in this world when `crossing` nodes
    /// (each keeping its size) have moved into other cells since the last spread step: said
    /// before a run, so that a project knows what its moving things cost at its cell size
    /// ([`crate::grid::update_ops`] with the entries now and, for each crossing node, the most
    /// cells a node of the largest size here can cover). Past `max(nodes, 1,024)` changes the
    /// update makes every entry afresh, and this says so. One pass over the nodes.
    pub fn moving_grid_ops(&self, crossing: u64) -> u64 {
        let n = self.nodes.len() as u64;
        let cell = self.config.cell_m;
        // A box `2h` wide covers at most `floor(2h / cell) + 2` cells on an axis, wherever it is.
        let most = self
            .nodes
            .iter()
            .map(|x| {
                let a = |h: f32| axis_cells(h, cell);
                (a(x.half.x) * a(x.half.y) * a(x.half.z)).min(u64::from(MAX_NODE_CELLS))
            })
            .max()
            .unwrap_or(0);
        let entries = crate::grid::entries_for(&self.nodes, cell);
        if crossing > n.max(1024) {
            let all = n * most;
            return crate::grid::update_ops(n, n, 0, entries, all, all);
        }
        let fresh = crossing.min(n) * most;
        crate::grid::update_ops(n, n, crossing, entries, entries + fresh, fresh)
    }

    /// The grid holds every node where it is now (no add, remove or move into other cells since
    /// the last spread step).
    pub fn grid_is_current(&self) -> bool {
        self.changes.is_empty()
    }

    /// Forgets the tick's acts (a copy made for a prediction starts with none).
    pub(crate) fn clear_acts(&mut self) {
        self.acts = 0;
    }

    /// Applies an act at once. At most [`MAX_ACTS_PER_TICK`] between two ticks; its sphere at
    /// most [`MAX_ACT_RADIUS`]. Its work is at most twice the node count plus one: the sphere's
    /// cells are looked up first (only when finding them, each lookup at [`lookup_cost`], costs
    /// no more than the node count), and when that and their entries would cost more than the
    /// node count, or the grid is out of date, every node is looked at once instead. An act never updates the grid (only a spread step does), so acts
    /// between adds and moves cost no grid work at all ([`ActReport::ops`]).
    pub fn act(&mut self, a: Act) -> Result<ActReport, ElementaError> {
        if self.acts >= MAX_ACTS_PER_TICK {
            return Err(ElementaError::limit(
                "acts",
                u64::from(MAX_ACTS_PER_TICK),
                u64::from(self.acts) + 1,
                format!("{MAX_ACTS_PER_TICK} acts in one tick already"),
            ));
        }
        let (lo, hi) = match a.kind {
            ActKind::Ignite => (0.0, 1.0),
            ActKind::Chill => (0.0, 2.0),
            ActKind::Wet => (0.0, 1.0),
        };
        if !a.amount.is_finite() || a.amount <= lo || a.amount > hi {
            return Err(ElementaError::range(&format!("{}.amount", a.kind.name()), f64::from(a.amount), f64::from(lo), f64::from(hi)));
        }
        let mut report = ActReport::default();
        let mut hit = std::mem::take(&mut self.hit);
        hit.clear();
        let reached = self.reach(a, &mut hit, &mut report);
        if let Err(e) = reached {
            self.hit = hit;
            return Err(e);
        }
        for &i in &hit {
            let n = &mut self.nodes[i as usize];
            let old = *n;
            match a.kind {
                ActKind::Ignite => {
                    if matches!(n.phase, Phase::Intact | Phase::Frozen) && a.amount > n.heat {
                        absorb(n, a.amount - n.heat);
                    }
                }
                ActKind::Chill => n.heat = (n.heat - a.amount).max(-1.0),
                ActKind::Wet => n.wet = (n.wet + a.amount).min(1.0),
            }
            self.node_sum = resum(self.node_sum, &old, n);
        }
        for &i in &hit {
            let id = self.nodes[i as usize].id;
            self.stir_id(id);
        }
        self.acts += 1;
        report.nodes = hit.len() as u32;
        self.hit = hit;
        self.calls_ops += report.ops();
        Ok(report)
    }

    /// The nodes an act reaches, into `hit` (each once; the order does not matter, as an act
    /// changes each node by itself).
    fn reach(&mut self, a: Act, hit: &mut Vec<u32>, report: &mut ActReport) -> Result<(), ElementaError> {
        match a.target {
            Target::Node(id) => {
                hit.push(self.index(id)? as u32);
                report.work = 1;
            }
            Target::Sphere { at, radius } => {
                if !finite3(at) || at.x.abs() > MAX_COORD || at.y.abs() > MAX_COORD || at.z.abs() > MAX_COORD {
                    return Err(ElementaError::range(&format!("{}.at", a.kind.name()), f64::from(at.length()), 0.0, f64::from(MAX_COORD)));
                }
                if !radius.is_finite() || !(0.0..=MAX_ACT_RADIUS).contains(&radius) {
                    return Err(ElementaError::range(&format!("{}.radius", a.kind.name()), f64::from(radius), 0.0, f64::from(MAX_ACT_RADIUS)));
                }
                // The sphere's cells with the rounding margin: every node `within` accepts has an
                // entry in them, so the grid's candidates hold every node the scan below would
                // reach, and `within` alone decides on both paths.
                let (clo, chi) = reach_box(at, Vec3::ZERO, radius, self.config.cell_m);
                let within = |n: &Node| box_gap(at, Vec3::ZERO, n.center, n.half) <= radius;
                let n = self.nodes.len() as u64;
                let cells = cells_in(clo, chi);
                let current = self.changes.is_empty();
                let look = lookup_cost(self.grid.len() as u64);
                let finding = cells.saturating_mul(look);
                self.ranges.clear();
                let mut entries = 0u64;
                if current && finding <= n {
                    for x in clo[0]..=chi[0] {
                        for y in clo[1]..=chi[1] {
                            for z in clo[2]..=chi[2] {
                                report.work += look as u32;
                                let (a, b) = self.grid.range([x, y, z]);
                                entries += (b - a) as u64;
                                self.ranges.push(([x, y, z], a, b));
                            }
                        }
                    }
                }
                if !current || finding > n || finding + entries > n {
                    // The grid out of date, or finding the cells and looking at their entries
                    // would cost more than there are nodes: every node once.
                    report.scanned = !current;
                    for (i, node) in self.nodes.iter().enumerate() {
                        report.work += 1;
                        if within(node) {
                            hit.push(i as u32);
                        }
                    }
                } else {
                    let all = self.grid.entries();
                    for &(c, a, b) in &self.ranges {
                        for e in &all[a..b] {
                            report.work += 1;
                            let node = &self.nodes[e.node as usize];
                            if first_shared_cell(node, clo, self.config.cell_m) == c && within(node) {
                                hit.push(e.node);
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }


    /// Advances one tick. Every `ticks_per_step` ticks a spread step runs: the grid is brought
    /// up to date, burning things heat their neighbours, phases change, everything relaxes, and
    /// events are queued.
    pub fn step(&mut self) -> &StepReport {
        self.tick = self.tick.saturating_add(1).min(MAX_TICK);
        self.acts = 0;
        let calls_ops = std::mem::take(&mut self.calls_ops);
        if !self.tick.is_multiple_of(u64::from(self.every)) {
            // Nothing moves between spread steps: the burning count is the last step's.
            self.report = StepReport { tick: self.tick, nodes: self.nodes.len() as u32, burning: self.report.burning, calls_ops, ..StepReport::default() };
            return &self.report;
        }
        self.spread();
        self.report.calls_ops = calls_ops;
        &self.report
    }

    fn spread(&mut self) {
        let dt = 1.0 / self.config.spread_hz as f32;
        let mut rep = StepReport { tick: self.tick, spread: true, nodes: self.nodes.len() as u32, ..StepReport::default() };
        let n = self.nodes.len();
        // The gains are 0 outside a step (each step zeroes what it gave): only a new tail is
        // written here, never the whole.
        self.gain.resize(n, 0.0);
        // What this step looks at: the stirred nodes (every burning or waiting node is one), in
        // index order. A node at rest is left alone unless heat reaches it below.
        let mut look = std::mem::take(&mut self.look);
        look.clear();
        if self.stir_all {
            look.extend(0..n as u32);
        } else {
            self.stir.sort_unstable();
            self.stir.dedup();
            for id in &self.stir {
                if let Ok(j) = self.nodes.binary_search_by_key(id, |x| x.id) {
                    look.push(j as u32);
                }
            }
        }
        self.stir.clear();
        self.stir_all = false;
        let mut touched = std::mem::take(&mut self.touched);
        touched.clear();
        // The grid is read only by burning nodes' queries and their embers: it is brought up to
        // date at a step where something burns (every burning node is looked at), and left as
        // it is at a step where nothing does, which then costs nothing for what was added,
        // moved or loaded (what changed waits in `changes` for the step that needs it; past
        // `max(nodes, 1,024)` changes it is made afresh then). What the grid holds is a function
        // of the nodes alone, so no result depends on when it was brought up to date.
        if look.iter().any(|&j| self.nodes[j as usize].phase == Phase::Burning) {
            rep.grid_ops = self.update_grid();
            rep.grid_updated = rep.grid_ops > 0;
        }
        rep.grid_entries = self.grid.len() as u32;

        // Heat given: burning nodes in id order from the cursor, round to the start, within the
        // work budget, each at most once a step. A burning node's query gives each neighbour it
        // reaches one step of heat; a query the budget cuts resumes at the next step where it
        // stopped, so every neighbour of one pass is given the same, once. What a node the
        // budget did not reach this step would have given is not given (with the same nodes
        // burning, no node is given more than with room). Gains are summed first and applied after, so no node's place in the order
        // changes another's result.
        let mut spend = Spend { used: 0, budget: u64::from(self.config.limits.work) };
        let resume = self.cursor;
        let start = look.partition_point(|&j| self.nodes[j as usize].id < resume.id);
        // A resumed query's skip list, marked by index (at most MAX_SKIP binary searches).
        let mut marked = 0usize;
        if resume.is_mid() && !self.skip.is_empty() {
            self.skip_mask.resize(n, false);
            for id in &self.skip {
                if let Ok(j) = self.nodes.binary_search_by_key(id, |x| x.id) {
                    self.skip_mask[j] = true;
                    marked += 1;
                }
            }
            rep.skip_ops = 2 * self.skip.len() as u64 * (1 + log2_ceil(n as u64 + 1));
        }
        let mut next_cursor = None;
        // Every burning node is among those looked at, so this is the burning nodes in id order
        // from the cursor, as a pass over every node would meet them.
        let m = look.len();
        for k in 0..m {
            let i = look[(start + k) % m] as usize;
            if self.nodes[i].phase != Phase::Burning {
                continue;
            }
            let id = self.nodes[i].id;
            if spend.used >= spend.budget {
                next_cursor.get_or_insert(Cursor { id, cell: 0, next: 0 });
                rep.deferred += 1;
                continue;
            }
            rep.processed += 1;
            let resumed = id == resume.id && resume.is_mid();
            let from = if resumed { (resume.cell, resume.next) } else { (0, 0) };
            let skip: &[bool] = if resumed && !self.skip.is_empty() { &self.skip_mask } else { &[] };
            let q = Query { nodes: &self.nodes, grid: &self.grid, config: &self.config, wind: self.wind };
            match q.heat(i, dt, from, skip, &mut self.gain, &mut touched, &mut spend, &mut rep) {
                Some((cell, next)) => {
                    rep.truncated += 1;
                    next_cursor.get_or_insert(Cursor { id, cell, next });
                }
                None => {
                    // The query is done: its ember, if it throws one, lands whole or not at all.
                    if let Some(at) = self.ember_at(i, dt) {
                        if q.ember(at, &mut self.gain, &mut touched, &mut spend, &mut rep) {
                            rep.embers += 1;
                        } else {
                            rep.embers_dropped += 1;
                        }
                    }
                }
            }
        }
        if marked > 0 {
            for id in &self.skip {
                if let Ok(j) = self.nodes.binary_search_by_key(id, |x| x.id) {
                    self.skip_mask[j] = false;
                }
            }
        }
        let next = next_cursor.unwrap_or_default();
        if !(next.is_mid() && next.id == resume.id && resume.is_mid()) {
            // The cut query finished (or another is cut now): its lists are spent.
            self.clear_cut();
        }
        self.cursor = next;
        rep.work = spend.used as u32;

        // Phases: first what ends (out, burnt, frozen, thawed), in id order; then what catches.
        let tick = self.tick;
        let mut events = std::mem::take(&mut self.step_events);
        events.clear();
        let ev = |kind, n: &Node, by| Event { tick, kind, id: n.id, at: n.center, by };
        // The nodes given heat are looked at too (each at most once, in index order), and every
        // one looked at is kept as it was, to tell at the end which have come to rest.
        if !touched.is_empty() {
            look.extend_from_slice(&touched);
            look.sort_unstable();
            look.dedup();
        }
        let mut before = std::mem::take(&mut self.before);
        before.clear();
        before.extend(look.iter().map(|&j| self.nodes[j as usize]));
        let mut burnt_ids = std::mem::take(&mut self.burnt_ids);
        burnt_ids.clear();
        let mut burning = 0u32;
        let mut sum = self.node_sum;
        for &j in &look {
            let j = j as usize;
            let node = &mut self.nodes[j];
            let m = &self.config.materials[usize::from(node.material)];
            rep.node_updates += 1;
            let old = *node;
            if self.gain[j] > 0.0 {
                absorb(node, self.gain[j]);
            }
            match node.phase {
                Phase::Burning => {
                    let ig = m.ignite.unwrap_or(0.0);
                    let out = if node.wet >= DOUSE {
                        Some(Cause::Wet)
                    } else if node.heat < ig {
                        Some(Cause::Cold)
                    } else {
                        None
                    };
                    if let Some(by) = out {
                        node.phase = Phase::Intact;
                        node.since = tick;
                        events.push(ev(EventKind::Extinguished, node, Some(by)));
                    } else if node.fuel <= 0.0 {
                        node.phase = Phase::Burnt;
                        node.since = tick;
                        events.push(ev(EventKind::Burnt, node, None));
                        burnt_ids.push(node.id);
                    }
                }
                Phase::Intact => {
                    if let Some(f) = m.freeze {
                        if node.heat <= f {
                            node.phase = Phase::Frozen;
                            node.since = tick;
                            events.push(ev(EventKind::Frozen, node, None));
                        }
                    }
                }
                Phase::Frozen => {
                    let f = m.freeze.unwrap_or(-1.0);
                    if node.heat > f + THAW_MARGIN {
                        node.phase = Phase::Intact;
                        node.since = tick;
                        events.push(ev(EventKind::Thawed, node, None));
                    }
                }
                Phase::Burnt => {}
            }
            burning += u32::from(node.phase == Phase::Burning);
            sum = resum(sum, &old, node);
            if old.phase != node.phase {
                self.phase_count[old.phase as usize] -= 1;
                self.phase_count[node.phase as usize] += 1;
            }
        }
        self.node_sum = sum;
        // A cut query whose node no longer burns gives up the rest of it.
        if self.cursor.is_mid() {
            let burns = self.node(self.cursor.id).is_some_and(|x| x.phase == Phase::Burning);
            if !burns {
                self.end_cut();
            }
        }
        // What catches: every ready node, longest waiting first, then hottest, then in an order
        // drawn afresh each step from the ids (a hash of id and tick), never by id itself: under
        // the burning limit the fire then grows where it was ready first, whichever way the
        // entities' ids run.
        // (A node at rest is never ready: a ready node is marked or waiting, so not at rest.)
        let limit = self.config.limits.burning;
        let mut queue = std::mem::take(&mut self.queue);
        queue.clear();
        let mut sum = self.node_sum;
        for &j in &look {
            let node = &mut self.nodes[j as usize];
            let m = &self.config.materials[usize::from(node.material)];
            if ready(node, m) {
                if node.ready_at == NOT_READY {
                    let old = *node;
                    node.ready_at = tick;
                    sum = resum(sum, &old, node);
                }
                queue.push((node.ready_at, node.heat, avalanche(node.id ^ tick.wrapping_mul(0x9e37_79b9_7f4a_7c15)), j));
            } else if node.ready_at != NOT_READY {
                let old = *node;
                node.ready_at = NOT_READY;
                sum = resum(sum, &old, node);
            }
        }
        rep.ordered = queue.len() as u32;
        rep.sort_ops = sort_ops(queue.len() as u64);
        queue.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(&b.2)).then(a.3.cmp(&b.3)));
        let room = limit.saturating_sub(burning) as usize;
        for &(_, _, _, j) in queue.iter().take(room) {
            let node = &mut self.nodes[j as usize];
            let old = *node;
            node.phase = Phase::Burning;
            node.since = tick;
            node.ready_at = NOT_READY;
            sum = resum(sum, &old, node);
            self.phase_count[old.phase as usize] -= 1;
            self.phase_count[Phase::Burning as usize] += 1;
            events.push(ev(EventKind::Ignited, node, None));
        }
        rep.waiting = queue.len().saturating_sub(room) as u32;
        let burning = burning + queue.len().min(room) as u32;
        self.queue = queue;
        let settling = self.settling();
        for &j in &look {
            let node = &mut self.nodes[j as usize];
            let m = &self.config.materials[usize::from(node.material)];
            let old = *node;
            relax(node, m, self.ambient, dt);
            if settling && self.gain[j as usize] <= 0.0 {
                settle(node, m, self.ambient);
            }
            sum = resum(sum, &old, node);
        }
        self.node_sum = sum;
        // Which looked-at nodes the next step must look at again: any burning, waiting, given
        // heat, or changed by this step. The rest are at rest: the same step, with no heat
        // given, would leave each the same to the bit. Their gains go back to 0.
        for (k, &j) in look.iter().enumerate() {
            let j = j as usize;
            let node = &self.nodes[j];
            let settled = node.phase != Phase::Burning && node.ready_at == NOT_READY && self.gain[j] <= 0.0 && same_bits(&before[k], node);
            if !settled {
                self.stir.push(node.id);
            }
            self.gain[j] = 0.0;
        }
        self.before = before;
        self.burnt_ids = burnt_ids;
        self.touched = touched;
        self.look = look;
        rep.sort_ops += sort_ops(events.len() as u64);
        events.sort_unstable_by_key(|e| (e.id, e.kind));
        rep.events = events.len() as u32;
        for e in &events {
            self.events.push(*e);
        }
        self.step_events = events;
        rep.burning = burning;
        self.report = rep;
    }

    /// Whether burning node `i`, its query done this step, throws an ember in this wind, and
    /// where it lands: a draw keyed by the run's ember key, the node's id and the tick (never by
    /// which nodes the budget reached before it), with chance `embers × dt`.
    fn ember_at(&self, i: usize, dt: f32) -> Option<Vec3> {
        let n = &self.nodes[i];
        let m = &self.config.materials[usize::from(n.material)];
        let speed = self.wind.length();
        if m.embers <= 0.0 || speed < EMBER_WIND {
            return None;
        }
        let draw = avalanche(self.ember_key ^ avalanche(n.id.wrapping_add(avalanche(self.tick))));
        let chance = (m.embers * dt * 16_777_216.0) as u32;
        if ((draw as u32) >> 8) >= chance {
            return None;
        }
        let frac = (draw >> 40) as f32 * (1.0 / 16_777_216.0);
        let dir = self.wind * (1.0 / speed);
        let dist = self.config.reach_m + frac * EMBER_M * (speed * 0.25).min(4.0);
        let out = n.half.x.max(n.half.y).max(n.half.z);
        Some(n.center + dir * (out + dist))
    }


    /// A summary for tools (`elementa_info`), within a few hundred bytes.
    pub fn info(&self) -> Json {
        let count = |p: Phase| self.nodes.iter().filter(|n| n.phase == p).count();
        Json::obj([
            ("tick", Json::from(self.tick)),
            ("nodes", Json::from(self.nodes.len())),
            ("burning", Json::from(count(Phase::Burning))),
            ("burnt", Json::from(count(Phase::Burnt))),
            ("frozen", Json::from(count(Phase::Frozen))),
            ("refused", Json::from(self.refused)),
            ("wind", Json::arr([Json::from(self.wind.x), Json::from(self.wind.y), Json::from(self.wind.z)])),
            ("ambient", Json::from(self.ambient)),
            ("hash", Json::from(format!("{:016x}", self.hash()))),
            ("config", self.config.to_json()),
        ])
    }
}

fn check_rate(config: &Config, tick_hz: u32) -> Result<u32, ElementaError> {
    if tick_hz == 0 || tick_hz > MAX_TICK_HZ || !tick_hz.is_multiple_of(config.spread_hz) {
        return Err(ElementaError::new(
            "bad_config",
            format!("the tick rate {tick_hz} must be 1 to {MAX_TICK_HZ} and a whole multiple of spread_hz {}", config.spread_hz),
        )
        .with("tick_hz", tick_hz)
        .with("spread_hz", config.spread_hz));
    }
    Ok(tick_hz / config.spread_hz)
}

/// The most cells a box of half size `h` covers on one axis, wherever it is: `floor(2h / cell) + 2`
/// (one more than its width in cells, as it may straddle a boundary at each end).
fn axis_cells(h: f32, cell: f32) -> u64 {
    (specula_core::dmath::floor(2.0 * h / cell) as u64).saturating_add(2)
}

/// The cell where a node and a query box first share: where the node is counted.
fn first_shared_cell(n: &Node, query_lo: [i32; 3], cell: f32) -> [i32; 3] {
    let lo = n.center - n.half;
    [cell_of(lo.x, cell).max(query_lo[0]), cell_of(lo.y, cell).max(query_lo[1]), cell_of(lo.z, cell).max(query_lo[2])]
}


struct Query<'a> {
    nodes: &'a [Node],
    grid: &'a Grid,
    config: &'a Config,
    wind: Vec3,
}

/// The work spent in a step against its budget.
struct Spend {
    used: u64,
    budget: u64,
}

impl Spend {
    /// One unit of work, if the budget has it.
    fn take(&mut self) -> bool {
        self.take_n(1)
    }

    /// `n` units of work at once, if the budget has them all (else none is taken).
    fn take_n(&mut self, n: u64) -> bool {
        if self.used + n > self.budget {
            return false;
        }
        self.used += n;
        true
    }

    fn left(&self) -> u64 {
        self.budget.saturating_sub(self.used)
    }
}

/// What looking up one cell costs in work: one, and the two binary searches over the grid's
/// `entries` that find where the cell's entries begin and end.
pub fn lookup_cost(entries: u64) -> u64 {
    1 + 2 * log2_ceil(entries + 1)
}

impl Query<'_> {
    /// Heats the neighbours of burning node `i` with one step's heat each, starting at `from`
    /// (a cell, counted in x, y, z order over the query's cells, and the least id to begin at in
    /// it), passing over the nodes `skip` marks (by index: passed already in this pass, and
    /// moved or gone since). `Some(where to resume)` when the budget cut it short; `None` when every cell
    /// was looked at.
    #[allow(clippy::too_many_arguments, reason = "one walk's inputs, all borrowed from the state")]
    fn heat(&self, i: usize, dt: f32, from: (u32, u64), skip: &[bool], gain: &mut [f32], touched: &mut Vec<u32>, spend: &mut Spend, rep: &mut StepReport) -> Option<(u32, u64)> {
        let a = &self.nodes[i];
        let m = &self.config.materials[usize::from(a.material)];
        if m.heat_out <= 0.0 {
            return None;
        }
        let reach = self.config.reach_m;
        let (lo, hi) = query_box(a, self.config);
        let look = lookup_cost(self.grid.len() as u64);
        let mut k = 0u32;
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let this = k;
                    k += 1;
                    if this < from.0 {
                        continue;
                    }
                    let at = if this == from.0 { from.1 } else { 0 };
                    if !spend.take_n(look) {
                        return Some((this, at));
                    }
                    rep.cells += 1;
                    rep.lookups += look as u32;
                    let entries = self.grid.cell([x, y, z]);
                    let mut first = 0;
                    if at > 0 {
                        // Resuming inside this cell: a binary search by id, counted.
                        let steps = log2_ceil(entries.len() as u64 + 1);
                        if !spend.take_n(steps) {
                            return Some((this, at));
                        }
                        rep.lookups += steps as u32;
                        first = entries.partition_point(|e| self.nodes[e.node as usize].id < at);
                    }
                    for e in &entries[first..] {
                        let j = e.node as usize;
                        let b = &self.nodes[j];
                        if !spend.take() {
                            return Some((this, b.id));
                        }
                        rep.checks += 1;
                        if j == i || skip.get(j) == Some(&true) {
                            continue;
                        }
                        if matches!(b.phase, Phase::Burning | Phase::Burnt) || first_shared_cell(b, lo, self.config.cell_m) != [x, y, z] {
                            continue;
                        }
                        let gap = box_gap(a.center, a.half, b.center, b.half);
                        if gap > reach {
                            continue;
                        }
                        if gain[j] == 0.0 {
                            touched.push(j as u32);
                        }
                        gain[j] += heat_rate(m.heat_out, gap, reach, lean(self.wind, a.center, b.center)) * dt;
                    }
                }
            }
        }
        None
    }

    /// An ember lands at `at`: the things whose boxes hold that point ([`holds`], by the corners
    /// the grid enters them by, so every one is in the point's cell) are given its heat, if the
    /// budget left holds the lookup and every entry of its cell; otherwise none is (`false`). So
    /// a cell holding as many entries as the work limit, or more, never takes an ember
    /// ([`Elementa::crowded_cells`]).
    fn ember(&self, at: Vec3, gain: &mut [f32], touched: &mut Vec<u32>, spend: &mut Spend, rep: &mut StepReport) -> bool {
        let c = self.config.cell_m;
        let lim = MAX_COORD + MAX_HALF * 2.0;
        let look = lookup_cost(self.grid.len() as u64);
        if at.x.abs() > lim || at.y.abs() > lim || at.z.abs() > lim || !spend.take_n(look) {
            return false;
        }
        rep.cells += 1;
        rep.lookups += look as u32;
        let entries = self.grid.cell([cell_of(at.x, c), cell_of(at.y, c), cell_of(at.z, c)]);
        if (entries.len() as u64) > spend.left() {
            return false;
        }
        for e in entries {
            spend.take();
            rep.checks += 1;
            let b = &self.nodes[e.node as usize];
            if !matches!(b.phase, Phase::Burning | Phase::Burnt) && holds(b.center, b.half, at) {
                if gain[e.node as usize] == 0.0 {
                    touched.push(e.node);
                }
                gain[e.node as usize] += EMBER_HEAT;
            }
        }
        true
    }
}

#[cfg(test)]
mod rest {
    //! A spread step looks only at what burns, waits, settles or is reached (`stir`): the same
    //! states as a step that looks at every node, and nothing at all once everything is at rest.
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    fn forest(e: &Elementa, n: usize) -> Vec<NodeDesc> {
        let cols = (0..).find(|c| c * c >= n).unwrap_or(1);
        let (grass, wood) = (e.config().material("grass").unwrap(), e.config().material("wood").unwrap());
        (0..n)
            .map(|i| {
                let k = (i as u64).wrapping_mul(2_654_435_761) % 7;
                let m = if k < 3 { wood } else { grass };
                let half = if m == wood { Vec3::new(0.35, 1.5, 0.35) } else { Vec3::new(0.3, 0.2, 0.3) };
                NodeDesc::new(1 + i as u64, m, Vec3::new((i % cols) as f32 + k as f32 * 0.04, half.y, (i / cols) as f32), half)
            })
            .collect()
    }

    fn sim(n: usize) -> Elementa {
        let config = Config::parse(r#"{"elements": 1, "limits": {"nodes": 32768, "burning": 512, "work": 20000}}"#).unwrap();
        let mut e = Elementa::new(config, 60, 9).unwrap();
        let nodes = forest(&e, n);
        e.add_many(&nodes).unwrap();
        e
    }

    /// The same history, one state stepping as it does and the other made to look at every node
    /// at each step: every tick's hash, events and report of what burns agree, through a fire
    /// in wind cut by a tight work limit, a winter and a thaw, acts, moves, removes and adds.
    #[test]
    fn looking_only_at_what_is_stirred_reaches_the_states_looking_at_everything_reaches() {
        let n = 3_000;
        let (mut a, mut b) = (sim(n), sim(n));
        let lit = Act { kind: ActKind::Ignite, target: Target::Sphere { at: Vec3::new(27.0, 0.5, 27.0), radius: 4.0 }, amount: 1.0 };
        let mut looked = (0u64, 0u64);
        for t in 0..1_500u64 {
            for e in [&mut a, &mut b] {
                match t {
                    5 => {
                        e.set_wind(Vec3::new(6.0, 0.0, 2.0)).unwrap();
                        e.act(lit).unwrap();
                    }
                    300 => e.set_ambient(-0.6).unwrap(),
                    500 => e.set_ambient(0.0).unwrap(),
                    600 => {
                        e.act(Act { kind: ActKind::Wet, target: Target::Sphere { at: Vec3::new(10.0, 0.5, 40.0), radius: 6.0 }, amount: 0.8 }).unwrap();
                        e.act(lit).unwrap();
                    }
                    700 => {
                        let ids: Vec<u64> = (1..400).step_by(3).collect();
                        e.remove_many(&ids);
                        e.move_node(1_000, Vec3::new(27.0, 1.5, 27.5), Vec3::new(0.35, 1.5, 0.35)).unwrap();
                    }
                    800 => {
                        let wood = e.config().material("wood").unwrap();
                        e.add(NodeDesc::new(90_000, wood, Vec3::new(30.0, 1.5, 30.0), Vec3::new(0.35, 1.5, 0.35)).heat(0.9)).unwrap();
                        e.act(Act { kind: ActKind::Chill, target: Target::Sphere { at: Vec3::new(40.0, 0.5, 10.0), radius: 5.0 }, amount: 0.5 }).unwrap();
                    }
                    _ => {}
                }
            }
            b.stir_everything();
            let (ra, rb) = (*a.step(), *b.step());
            assert_eq!(a.phase_counts(), a.phase_counts_full(), "tick {t}: the kept phase counts");
            assert!(a.pending_grid_ops_bound() >= a.pending_grid_ops(), "tick {t}: the bound is at least the work");
            assert_eq!(a.pending_grid_ops_bound() == 0, a.pending_grid_ops() == 0, "tick {t}: no work, no bound");
            if t % 250 == 0 {
                let l = Elementa::load(&a.save()).unwrap();
                assert_eq!(l.phase_counts(), a.phase_counts(), "tick {t}: a load's phase counts");
                assert!(l.pending_grid_ops_bound() >= l.pending_grid_ops(), "tick {t}: the bound after a load");
            }
            assert_eq!(a.hash(), b.hash(), "tick {t}");
            assert_eq!((ra.burning, ra.waiting, ra.events, ra.work), (rb.burning, rb.waiting, rb.events, rb.work), "tick {t}");
            assert_eq!(a.burnt_now().collect::<Vec<_>>(), b.burnt_now().collect::<Vec<_>>(), "tick {t}");
            assert_eq!(a.take_events().list, b.take_events().list, "tick {t}");
            assert_eq!(a.hash(), a.hash_full(), "tick {t}: the kept sum");
            looked.0 += u64::from(ra.node_updates);
            looked.1 += u64::from(rb.node_updates);
        }
        // (592,427 against 732,295 when written: a winter and a thaw stir every node, and a node
        // given heat is looked at until its heat has settled to the bit, which in f32 near an
        // ambient of 0 takes thousands of steps: this forest came to rest 69,582 ticks later.)
        assert!(looked.0 < looked.1, "looking only at the stirred is the lesser work: {looked:?}");
    }

    fn lit(at: Vec3) -> Act {
        Act { kind: ActKind::Ignite, target: Target::Sphere { at, radius: 4.0 }, amount: 1.0 }
    }

    /// A fire that has gone out comes to rest: every node is at rest within the spread steps the
    /// slowest cooling here (wood's 0.1 a second, at the default 10 steps a second) takes to bring
    /// the hottest heat (1) within [`SETTLE_HEAT`] of the ambient (966 steps), and a spread step
    /// then looks at nothing. (Before settling, this forest was still stirred thousands of steps
    /// later: a heat cooling by a factor each step reaches the ambient to the bit only when the
    /// factor's product rounds to it.)
    #[test]
    fn a_fire_gone_out_comes_to_rest_and_a_step_then_looks_at_nothing() {
        let mut e = sim(1_200);
        let spread = |e: &mut Elementa| loop {
            let r = *e.step();
            if r.spread {
                return r;
            }
        };
        e.act(lit(Vec3::new(17.0, 0.5, 17.0))).unwrap();
        let mut steps = 0u32;
        loop {
            let r = spread(&mut e);
            steps += 1;
            assert!(steps < 20_000, "the fire goes out");
            if steps > 5 && r.burning == 0 && r.waiting == 0 {
                break;
            }
        }
        assert!(e.nodes().iter().filter(|n| n.phase == Phase::Burnt).count() > 100, "a fire burnt out");
        let dt = 1.0 / e.config().spread_hz as f32;
        let slowest = ["grass", "wood"].map(|m| e.config().materials[usize::from(e.config().material(m).unwrap())].cool).into_iter().fold(f32::MAX, f32::min);
        let (mut h, mut bound) = (1.0f32, 0u32);
        while h > SETTLE_HEAT {
            h *= 1.0 - (slowest * dt).min(1.0);
            bound += 1;
        }
        assert_eq!(bound, 966, "the stated bound");
        let mut quiet = 0u32;
        while e.stirred() > 0 {
            spread(&mut e);
            quiet += 1;
            assert!(quiet <= bound, "still {} stirred {quiet} steps after the fire went out", e.stirred());
        }
        let r = spread(&mut e);
        assert_eq!(r.node_updates, 0, "a step after the fire looks at nothing");
        assert!(e.nodes().iter().all(|n| n.heat.to_bits() == e.ambient().to_bits()), "every node is at the ambient");
    }

    /// A walk of the world adds a slice a tick up to the node limit: past [`ROOM_AT_ONCE`] nodes no
    /// buffer grows again, so no add copies what is held (it did at every power of two: the one walk
    /// tick over its budget, at 32,768 nodes).
    #[test]
    fn adding_up_to_the_node_limit_grows_no_buffer_past_the_first_thousand() {
        let config = Config::parse(r#"{"elements": 1, "limits": {"nodes": 32768}}"#).unwrap();
        let mut e = Elementa::new(config, 60, 9).unwrap();
        let all = forest(&e, 32_768 + 512);
        let mut held: Option<Vec<usize>> = None;
        for slice in all.chunks(256) {
            let r = e.add_many(slice).unwrap();
            e.step();
            let caps = e.capacities();
            if e.nodes().len() > ROOM_AT_ONCE {
                match &held {
                    Some(h) => assert_eq!(h, &caps, "a buffer grew at {} nodes", e.nodes().len()),
                    None => held = Some(caps),
                }
            }
            assert!(r.added as usize + r.left_out as usize == slice.len());
        }
        assert_eq!(e.nodes().len(), 32_768, "the limit holds");
    }

    /// Settling changes when a node reaches the ambient, never what burns: in five scenarios
    /// (a calm fire, a fire in wind with embers, one cut by a tight work limit, the history of
    /// the test above with a winter, a thaw, wetting, removes, adds and a chill, and a winter with
    /// ice and snow warmed again), a run that settles and one that does not ignite the same
    /// things, burn out the same things, freeze and thaw the same things, and end with every node
    /// in the same phase.
    #[test]
    fn settling_changes_no_fires_outcome() {
        type Script = fn(u64, &mut Elementa);
        let calm: Script = |t, e| {
            if t == 5 {
                e.act(lit(Vec3::new(17.0, 0.5, 17.0))).unwrap();
            }
        };
        let windy: Script = |t, e| {
            if t == 5 {
                e.set_wind(Vec3::new(9.0, 0.0, 3.0)).unwrap();
                e.act(lit(Vec3::new(8.0, 0.5, 17.0))).unwrap();
            }
        };
        let history: Script = |t, e| match t {
            5 => {
                e.set_wind(Vec3::new(6.0, 0.0, 2.0)).unwrap();
                e.act(lit(Vec3::new(17.0, 0.5, 17.0))).unwrap();
            }
            300 => e.set_ambient(-0.6).unwrap(),
            500 => e.set_ambient(0.0).unwrap(),
            600 => {
                e.act(Act { kind: ActKind::Wet, target: Target::Sphere { at: Vec3::new(10.0, 0.5, 25.0), radius: 6.0 }, amount: 0.8 }).unwrap();
                e.act(lit(Vec3::new(25.0, 0.5, 8.0))).unwrap();
            }
            700 => {
                let ids: Vec<u64> = (1..400).step_by(3).collect();
                e.remove_many(&ids);
            }
            800 => {
                let wood = e.config().material("wood").unwrap();
                e.add(NodeDesc::new(90_000, wood, Vec3::new(30.0, 1.5, 30.0), Vec3::new(0.35, 1.5, 0.35)).heat(0.9)).unwrap();
                e.act(Act { kind: ActKind::Chill, target: Target::Sphere { at: Vec3::new(30.0, 0.5, 5.0), radius: 5.0 }, amount: 0.5 }).unwrap();
            }
            _ => {}
        };
        let winter: Script = |t, e| match t {
            0 => {
                let (ice, snow) = (e.config().material("ice").unwrap(), e.config().material("snow").unwrap());
                let cold: Vec<NodeDesc> = (0..200u64).map(|i| NodeDesc::new(50_000 + i, if i % 2 == 0 { ice } else { snow }, Vec3::new((i % 20) as f32 + 40.0, 0.3, (i / 20) as f32), Vec3::new(0.3, 0.3, 0.3))).collect();
                e.add_many(&cold).unwrap();
                e.set_ambient(-0.3).unwrap();
            }
            900 => e.set_ambient(0.2).unwrap(),
            1_000 => {
                e.act(lit(Vec3::new(17.0, 0.5, 17.0))).unwrap();
            }
            _ => {}
        };
        let scenarios: [(&str, &str, Script); 5] = [
            ("calm", r#"{"elements": 1}"#, calm),
            ("windy", r#"{"elements": 1}"#, windy),
            ("tight work", r#"{"elements": 1, "limits": {"burning": 24, "work": 1024}}"#, calm),
            ("history", r#"{"elements": 1, "limits": {"nodes": 32768, "burning": 512, "work": 20000}}"#, history),
            ("winter", r#"{"elements": 1}"#, winter),
        ];
        for (name, config, script) in scenarios {
            let run = |unsettled: bool| {
                let mut e = Elementa::new(Config::parse(config).unwrap(), 60, 9).unwrap();
                e.unsettled = unsettled;
                let nodes = forest(&e, 1_200);
                e.add_many(&nodes).unwrap();
                let (mut lit, mut burnt, mut frozen, mut thawed) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
                let mut was: BTreeMap<u64, Phase> = BTreeMap::new();
                for t in 0..6_000u64 {
                    script(t, &mut e);
                    e.step();
                    burnt.extend(e.burnt_now());
                    for n in e.nodes() {
                        let before = was.insert(n.id, n.phase);
                        match (before, n.phase) {
                            (_, Phase::Burning) => {
                                lit.insert(n.id);
                            }
                            (Some(Phase::Intact) | None, Phase::Frozen) => {
                                frozen.insert(n.id);
                            }
                            (Some(Phase::Frozen), Phase::Intact) => {
                                thawed.insert(n.id);
                            }
                            _ => {}
                        }
                    }
                }
                let phases: Vec<(u64, Phase)> = e.nodes().iter().map(|n| (n.id, n.phase)).collect();
                (lit, burnt, frozen, thawed, phases, e.burning())
            };
            let (a, b) = (run(false), run(true));
            assert!(!a.0.is_empty(), "{name}: something burns");
            assert_eq!((&a.0, &a.1, &a.2, &a.3, a.5), (&b.0, &b.1, &b.2, &b.3, b.5), "{name}: what ignites, burns out, freezes and thaws");
            assert_eq!(a.4, b.4, "{name}: every node's phase at the end");
        }
    }

    /// A spread step with nothing burning, nothing waiting and nothing settling looks at no node:
    /// at 20,000 nodes freshly added, the first spread step looks at each once, and then none.
    /// A new ambient, or a load, has every node looked at once more.
    #[test]
    fn a_spread_step_with_nothing_burning_looks_at_nothing() {
        let mut e = sim(20_000);
        let spread = |e: &mut Elementa| loop {
            let r = *e.step();
            if r.spread {
                return r;
            }
        };
        assert_eq!(spread(&mut e).node_updates, 20_000, "new nodes are looked at");
        for _ in 0..5 {
            assert_eq!(spread(&mut e).node_updates, 0, "nothing is stirred");
        }
        assert_eq!(e.stirred(), 0);
        e.set_ambient(0.0).unwrap();
        assert_eq!(spread(&mut e).node_updates, 0, "the same ambient stirs nothing");
        e.set_ambient(0.3).unwrap();
        assert_eq!(spread(&mut e).node_updates, 20_000, "a new ambient stirs everything");
        let mut f = Elementa::load(&e.save()).unwrap();
        assert_eq!(f.stirred(), 20_000, "a load looks at everything once");
        assert_eq!(e.hash(), f.hash(), "loaded");
        let h = e.hash();
        let _ = spread(&mut e);
        assert_eq!(spread(&mut f).node_updates, 20_000);
        assert_eq!(e.hash(), f.hash(), "a loaded state goes on alike");
        assert_ne!(e.hash(), h, "warming towards the new ambient goes on");
    }
}
