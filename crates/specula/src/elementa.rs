//! Elementa in the engine (docs/design/EFFECTUS.md, "Elementa in the engine"): the deterministic
//! simulation of fire, cold and wetness (`specula_elementa`) ticking with the world.
//!
//! - **What is tracked.** An entity carrying the prop `element` (`"element": "wood"`, or
//!   `{"material": "wood", "fuel_s": 90, "heat": 0.5, "wet": 0.2, "size": [1, 3, 1]}`; `false`
//!   leaves out a thing its tag would put in), or a tag the project's `elements.json` maps to a
//!   material. World data both: journaled, saved, hashed, written through the write policy as
//!   any prop or tag is. Its box is its world bounds (a model's is its unit box under its
//!   transform, since a model's built bounds arrive from a worker; `size` gives a box of its own,
//!   centred on the entity); a group is a point. Transient entities are never tracked. A thing
//!   whose `element` is wrong is not tracked, and why is kept by id ([`Host::problems`]).
//! - **The config** is the project's `elements.json`, read from the project store (world data,
//!   never the disk); without one, the built-in materials and limits. A changed file starts the
//!   simulation again from the world at the next tick (a fire burning then is gone: traced).
//! - **The tick.** After physics, once each tick: the change feed (only the entities that changed
//!   since the last tick, from the world's own change record; every entity only at the first
//!   tick and after a load), fed **in one fixed order**: removes by id, then moves by id, then
//!   one `add_many` of the rest; then the world's wind; then the acts modules asked for, in the
//!   order they were asked; then the step. The same in a live run, a scripted run, a load and a
//!   prediction, since all of them go through [`Host::tick`].
//! - **Past the node limit** nothing is refused by the crate: the lowest ids are added while
//!   there is room, the rest wait ([`Host::waiting`]) and are added, lowest first, as room comes.
//!   A run and a load of its save hold the same set, so they add the same nodes at the same tick.
//! - **It writes nothing in the world** (AGENTS.md rule 13). What happened is told to the rules
//!   at the next tick as the engine event `element` with `kind` (`ignited`, `burnt`,
//!   `extinguished`, `frozen`, `thawed`, or `more` with the counts past the ceiling): event names
//!   are `[a-z][a-z0-9_]*`, so the design's `element.burnt` is `element` with `kind: "burnt"`.
//! - **A fixed offset** ([`OFFSET`], 5/128 m on each axis) is added to every position and act
//!   given to Elementa and taken from every place it reports, so that a world on whole or half
//!   coordinates does not lay its boxes on cell boundaries, where the crate's rounding margin
//!   doubles a query's cost.
//! - **Saved** as the section `elementa` (the crate's section, and the acts asked for and not
//!   yet applied); **hashed** on its own (`world_hash`'s `elementa`, the desync detector's and
//!   the save header's subsystem `elementa`, a playtest checkpoint's part `elementa`).

use crate::world::{Entity, Shape, World, WorldError};
use specula_core::bytes::{ByteReader, ByteWriter, DecodeError};
use specula_core::hash::StableHasher;
use specula_core::math::Vec3;
use specula_core::trace::Subsystem;
use specula_core::Json;
use specula_elementa::{Act, ActKind, Burnt, Config, Elementa, ElementaError, EventKind, Events, NodeDesc, Phase, StepReport, Target};
use specula_sdk::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Elementa's trace events (docs/design/TRACE.md).
pub static ELEMENTA: Subsystem = Subsystem::new("elementa");

/// The name fire's own writes are journaled under.
pub const AGENT: &str = "elementa";
/// The tag that keeps a thing from being destroyed or charred by fire (it still burns, and the
/// rules hear it); `"element": {"fireproof": true}` does the same.
pub const FIREPROOF_TAG: &str = "fireproof";
/// The tag a charred thing is given.
pub const CHARRED_TAG: &str = "charred";
/// A charred thing's colour (sRGB).
pub const CHAR_COLOR: [f32; 3] = [0.09, 0.08, 0.07];
/// Things fire destroys or chars in one tick, at most: the rest wait for the next, lowest id first.
pub const MAX_DESTROY_PER_TICK: usize = 64;
/// Things below a burnt-out thing looked at for a fireproof one, at most: past it, the thing is
/// charred instead of deleted (its subtree is never deleted unseen).
pub const MAX_WALK: usize = 4096;
/// Ids of things fire destroyed, kept so that one brought back (`world_undo`) returns burnt
/// out, never to burn again: at most this many, the lowest dropped first.
pub const MAX_DESTROYED_KEPT: usize = 16_384;
/// Things waiting to be destroyed, at most (never more than are tracked).
pub const MAX_DOOMED: usize = specula_elementa::config::MAX_NODES as usize;

/// What fire does to a thing that burnt out ([`fate`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// Deleted, with what is below it.
    Gone,
    /// Kept, coloured as ash and tagged `charred`.
    Charred,
    /// Left as it was (its material keeps it, or it is fireproof, or it is no longer there).
    Spared,
}

impl Fate {
    pub fn name(self) -> &'static str {
        match self {
            Fate::Gone => "gone",
            Fate::Charred => "charred",
            Fate::Spared => "kept",
        }
    }
}

/// Whether a thing is marked as never destroyed by fire.
pub fn fireproof(e: &Entity) -> bool {
    e.tags.contains(FIREPROOF_TAG) || e.props.get(PROP).and_then(|p| p.get("fireproof")).and_then(Json::as_bool) == Some(true)
}

/// What fire does to entity `id` that burnt out, under its material's word: a fireproof thing
/// is spared; one with a fireproof thing below it, or more below it than [`MAX_WALK`], is
/// charred instead of deleted.
pub fn fate(world: &World, burnt: Burnt, id: u64) -> Fate {
    let Some(e) = world.get(id) else { return Fate::Spared };
    if burnt == Burnt::Kept || fireproof(e) {
        return Fate::Spared;
    }
    if burnt == Burnt::Charred {
        return Fate::Charred;
    }
    let (mut stack, mut seen) = (vec![id], 0usize);
    while let Some(at) = stack.pop() {
        for c in world.children_of(Some(at)) {
            seen += 1;
            if seen > MAX_WALK || world.get(c).is_some_and(fireproof) {
                return Fate::Charred;
            }
            stack.push(c);
        }
    }
    Fate::Gone
}

/// The tracked things a deletion of `id` takes with it (itself and the tracked things below
/// it), by id.
fn tracked_below(world: &World, sim: &Elementa, id: u64) -> Vec<u64> {
    let mut out = vec![id];
    let mut stack = vec![id];
    while let Some(at) = stack.pop() {
        for c in world.children_of(Some(at)) {
            if sim.node(c).is_some() {
                out.push(c);
            }
            stack.push(c);
        }
    }
    out.sort_unstable();
    out
}

/// What fire would destroy, decided from the world as it is, for a prediction (nothing in the
/// world moves in one): each burnable node's fate and, for those deleted, the nodes that go.
pub struct Doom {
    fates: BTreeMap<u64, (Fate, Vec<u64>)>,
    doomed: BTreeSet<u64>,
}

impl Doom {
    /// Between two steps of a prediction, as the engine's destruction and the next tick's sync
    /// do in a run: what burnt out joins the queue; at most [`MAX_DESTROY_PER_TICK`] of it,
    /// lowest first, is destroyed, and the nodes a deletion takes go, by id.
    pub fn between(&mut self, sim: &mut Elementa, ev: &Events) {
        for e in ev.list.iter().filter(|e| e.kind == EventKind::Burnt) {
            if self.fates.get(&e.id).is_some_and(|(f, _)| *f != Fate::Spared) && self.doomed.len() < MAX_DOOMED {
                self.doomed.insert(e.id);
            }
        }
        let taken: Vec<u64> = self.doomed.iter().copied().take(MAX_DESTROY_PER_TICK).collect();
        let mut gone = Vec::new();
        for id in taken {
            self.doomed.remove(&id);
            if let Some((Fate::Gone, below)) = self.fates.get(&id) {
                gone.extend(below.iter().copied());
            }
        }
        gone.sort_unstable();
        gone.dedup();
        for id in gone {
            sim.remove(id);
        }
    }
}

/// The project file that says what is made of what (`elements.json` at the project's root).
pub const FILE: &str = "elements.json";
/// The prop that puts a thing in Elementa.
pub const PROP: &str = "element";
/// Added to every position and act given to Elementa, on each axis, and taken from every place
/// it reports: an odd multiple of 1/128 m, so that no box whose sides lie on a grid of 1/64 m
/// (whole, half, quarter coordinates and their reaches) lies on a cell boundary of any cell
/// that is a multiple of 1/64 m (EFFECTUS.md, "Avoiding the margin's doubled cost").
pub const OFFSET: f32 = 5.0 / 128.0;
/// The seed of Elementa's ember key: one fixed number, so that every run of a world is the same.
pub const SEED: u64 = 0x656c_656d_656e_7461;
/// Recent tick hashes kept (as physics keeps its own).
pub const HASHES: usize = 256;
/// Things not tracked because their `element` is wrong, kept by id at most (the rest counted).
pub const MAX_PROBLEMS: usize = 256;
/// Acts waiting for the next tick, at most (the crate's own ceiling a tick): more are dropped
/// and counted.
pub const MAX_PENDING_ACTS: usize = specula_elementa::sim::MAX_ACTS_PER_TICK as usize;
/// The engine's framing of the save section; the crate's section is inside it.
pub const SECTION_VERSION: u32 = 1;
/// Events Elementa tells the rules in one tick, at most; the rest are one `more` event.
pub const MAX_TOLD: usize = 64;
/// Room among the modules' waiting events that Elementa never takes (as physics keeps).
pub const EVENTS_KEPT_FREE: usize = crate::physics_told::EVENTS_KEPT_FREE;
/// Step times kept for `elementa_info` (this machine's: never hashed, never in a result).
const TIMES: usize = 64;

/// An act a module asked for (`Cx::ignite` and the rest), in world coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Asked {
    pub kind: ActKind,
    pub target: Target,
    pub amount: f32,
}

impl Asked {
    /// The act as Elementa takes it (the sphere's centre offset).
    fn act(&self) -> Act {
        let target = match self.target {
            Target::Node(id) => Target::Node(id),
            Target::Sphere { at, radius } => Target::Sphere { at: at + offset(), radius },
        };
        Act { kind: self.kind, target, amount: self.amount }
    }

    /// Checks an act's numbers (a module's request, a saved act, a tool's scenario).
    pub fn check(kind: ActKind, target: Target, amount: f32) -> Result<Asked, String> {
        let most = match kind {
            ActKind::Ignite | ActKind::Wet => 1.0,
            ActKind::Chill => 2.0,
        };
        if !amount.is_finite() || amount <= 0.0 || amount > most {
            return Err(format!("the {} amount must be above 0 and at most {most}", kind.name()));
        }
        if let Target::Sphere { at, radius } = target {
            let lim = specula_elementa::grid::MAX_COORD - 1.0;
            if ![at.x, at.y, at.z].iter().all(|c| c.is_finite() && c.abs() <= lim) {
                return Err(format!("'at' must be three finite numbers within ±{lim} m"));
            }
            let r = specula_elementa::sim::MAX_ACT_RADIUS;
            if !radius.is_finite() || radius <= 0.0 || radius > r {
                return Err(format!("'radius' must be above 0 and at most {r} m"));
            }
        }
        Ok(Asked { kind, target, amount })
    }
}

/// The fixed offset as a vector.
pub fn offset() -> Vec3 {
    Vec3::new(OFFSET, OFFSET, OFFSET)
}

/// What a tracked thing should be: its material, its box (offset) and the numbers it starts with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Want {
    pub material: u16,
    pub center: Vec3,
    pub half: Vec3,
    pub fuel_s: Option<f32>,
    pub heat: Option<f32>,
    pub wet: Option<f32>,
}

impl Want {
    fn desc(&self, id: u64) -> NodeDesc {
        NodeDesc { id, material: self.material, center: self.center, half: self.half, fuel_s: self.fuel_s, heat: self.heat, wet: self.wet }
    }

    /// As [`Want::desc`], for a thing fire destroyed that came back (`world_undo`): burnt out,
    /// with no fuel, never to catch again.
    fn desc_after(&self, id: u64, destroyed: &BTreeSet<u64>) -> NodeDesc {
        let mut d = self.desc(id);
        if destroyed.contains(&id) {
            d.fuel_s = Some(0.0);
            d.heat = Some(0.0);
        }
        d
    }
}

fn problem(code: &'static str, message: impl Into<String>) -> Json {
    Json::obj([("error", Json::from(code)), ("message", Json::from(message.into()))])
}

/// The keys an `element` object may have.
const KEYS: [&str; 6] = ["material", "fuel_s", "heat", "wet", "size", "fireproof"];

/// Whether and as what entity `e` is tracked under `config`: `Ok(None)` when it is not, an
/// error (a structured problem) when its `element` is wrong.
pub fn member(config: &Config, e: &Entity) -> Result<Option<Want>, Json> {
    if e.transient {
        return Ok(None);
    }
    let by_tag = || e.tags.iter().find_map(|t| config.tag(t));
    let named = |name: &str| {
        config.material(name).ok_or_else(|| {
            let names: Vec<&str> = config.materials.iter().map(|m| m.name.as_str()).collect();
            problem("unknown_material", format!("'element' names material '{}': there is none of that name (there are: {})", crate::bounds::echo(name), names.join(", ")))
        })
    };
    let (material, fuel_s, heat, wet, size) = match e.props.get(PROP) {
        None | Some(Json::Null) => match by_tag() {
            Some(m) => (m, None, None, None, None),
            None => return Ok(None),
        },
        Some(Json::Bool(false)) => return Ok(None),
        Some(Json::Str(name)) => (named(name)?, None, None, None, None),
        Some(Json::Obj(fields)) => {
            if let Some((k, _)) = fields.iter().find(|(k, _)| !KEYS.contains(&k.as_str())) {
                return Err(problem("unknown_key", format!("'element' has no key '{}' (it takes: {})", crate::bounds::echo(k), KEYS.join(", "))));
            }
            let num = |key: &str, min: f64, max: f64| -> Result<Option<f32>, Json> {
                match e.props.get(PROP).and_then(|o| o.get(key)) {
                    None | Some(Json::Null) => Ok(None),
                    Some(v) => match v.as_f64() {
                        Some(x) if x.is_finite() && (min..=max).contains(&x) => Ok(Some(x as f32)),
                        _ => Err(problem("out_of_range", format!("'element.{key}' must be a number from {min} to {max}"))),
                    },
                }
            };
            let material = match fields.iter().find(|(k, _)| k == "material").map(|(_, v)| v) {
                Some(Json::Str(name)) => named(name)?,
                Some(_) => return Err(problem("invalid", "'element.material' must be a material's name")),
                None => by_tag().ok_or_else(|| problem("no_material", "'element' names no material, and no tag of this thing is in elements.json's tags"))?,
            };
            let size = match fields.iter().find(|(k, _)| k == "size").map(|(_, v)| v) {
                None | Some(Json::Null) => None,
                Some(v) => {
                    let most = 2.0 * f64::from(specula_elementa::sim::MAX_HALF);
                    let s: Option<Vec<f64>> = v.as_array().filter(|a| a.len() == 3).and_then(|a| a.iter().map(Json::as_f64).collect());
                    match s {
                        Some(s) if s.iter().all(|x| x.is_finite() && (0.0..=most).contains(x)) => Some(Vec3::new(s[0] as f32, s[1] as f32, s[2] as f32)),
                        _ => return Err(problem("out_of_range", format!("'element.size' must be [x, y, z], each 0 to {most} m"))),
                    }
                }
            };
            (material, num("fuel_s", 0.0, f64::from(specula_elementa::config::MAX_FUEL_S))?, num("heat", -1.0, 1.0)?, num("wet", 0.0, 1.0)?, size)
        }
        Some(_) => return Err(problem("invalid", "'element' must be a material's name, an object ({material, fuel_s, heat, wet, size}) or false")),
    };
    let (center, half) = entity_box(e, size);
    let center = center + offset();
    check_box(config, center, half)?;
    Ok(Some(Want { material, center, half, fuel_s, heat, wet }))
}

/// An entity's box in the world (centre, half size), before the offset: its world bounds, a
/// model's unit box under its transform (a model's built bounds come from a worker, so they are
/// never read), a point for a thing with no geometry, or `size` centred on its position.
pub fn entity_box(e: &Entity, size: Option<Vec3>) -> (Vec3, Vec3) {
    if let Some(s) = size {
        return (e.world_position(), s * 0.5);
    }
    let local = match e.shape {
        Shape::Model => Some((Vec3::new(-0.5, -0.5, -0.5), Vec3::new(0.5, 0.5, 0.5))),
        _ => e.local_bounds(),
    };
    let Some((lo, hi)) = local else { return (e.world_position(), Vec3::ZERO) };
    let m = e.model();
    let mut min = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
    let mut max = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for i in 0..8 {
        let c = Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z });
        let p = m.transform_point(c);
        min = min.min(p);
        max = max.max(p);
    }
    ((min + max) * 0.5, (max - min) * 0.5)
}

/// The crate's own checks of a node's box, made before it is given (so that one wrong thing
/// never refuses a whole batch): finite, within the crate's coordinates and half sizes, and
/// covering at most its cells.
fn check_box(config: &Config, center: Vec3, half: Vec3) -> Result<(), Json> {
    use specula_elementa::grid::{cell_box, cells_in, MAX_COORD, MAX_NODE_CELLS};
    let max_half = specula_elementa::sim::MAX_HALF;
    if ![center.x, center.y, center.z].iter().all(|c| c.is_finite() && c.abs() <= MAX_COORD) {
        return Err(problem("out_of_range", format!("the thing is outside Elementa's world: every coordinate must be within ±{} m", MAX_COORD - OFFSET)));
    }
    if ![half.x, half.y, half.z].iter().all(|h| h.is_finite() && (0.0..=max_half).contains(h)) {
        return Err(problem("out_of_range", format!("the thing is larger than Elementa takes: at most {} m on a side", 2.0 * max_half)));
    }
    let (lo, hi) = cell_box(center - half, center + half, config.cell_m);
    let cells = cells_in(lo, hi);
    if cells > u64::from(MAX_NODE_CELLS) {
        return Err(Json::obj([
            ("error", Json::from("too_large")),
            (
                "message",
                Json::from(format!(
                    "the thing covers {cells} cells of {} m; Elementa takes at most {MAX_NODE_CELLS}: give it 'element.size', make it several things, or a larger cell_m",
                    config.cell_m
                )),
            ),
            ("cells", Json::from(cells)),
        ]));
    }
    Ok(())
}

fn bits(v: Vec3) -> [u32; 3] {
    [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]
}

/// The config a project's file says, or why not (the file's own structured error).
pub fn parse_config(text: &str) -> Result<Config, ElementaError> {
    Config::parse(text)
}

/// Whether a project's `elements.json` would run at `tick_hz`, and what its limits cost, said
/// when the file is written (`project_kinds`). The cost is a counted bound, the same on every
/// machine.
pub fn cost_line(config: &Config) -> String {
    let w = config.worst_case();
    format!(
        "at its limits ({} nodes, {} burning, work {} a step, {} steps a second) a spread step costs at most {} ops and a grid update at most {} (counted bounds; elementa_info says what a step cost)",
        config.limits.nodes, config.limits.burning, config.limits.work, w.steps_per_second, w.ops_per_step, w.grid_ops
    )
}

/// What changed in the limits' biting since the last step (for traces on a change only).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Biting {
    work: bool,
    burning: bool,
    nodes: bool,
    crowded: u32,
}

/// Elementa's place in the engine: the simulation, and what feeds and reads it.
#[derive(Default)]
pub struct Host {
    /// `None` until anything is tracked or a project names its elements.
    sim: Option<Box<Elementa>>,
    /// The config a new simulation starts with: the file's, or the built-in one.
    base: Option<Config>,
    /// The project store's hash of the `elements.json` the config came from (`None`: no file).
    file: Option<u64>,
    /// The file was looked at (so a missing one means the defaults, not "not yet").
    file_seen: bool,
    /// Why the project's file is not what runs (it does not parse, the tick rate does not suit).
    config_problem: Option<Json>,
    /// `(world generation, draw epoch)` synced up to.
    synced: Option<(u64, u64)>,
    /// Tracked things that have no node: past the node limit, lowest ids added first as room comes.
    waiting: BTreeSet<u64>,
    /// Things not tracked because their `element` is wrong, by id.
    problems: BTreeMap<u64, Json>,
    /// Problems past [`MAX_PROBLEMS`] (not kept).
    problems_more: u64,
    /// Acts asked for and not yet given (applied at the next tick, in order).
    pending: Vec<Asked>,
    /// Recent tick hashes, `(tick, hash)`.
    pub hashes: VecDeque<(u64, u64)>,
    /// The last step's report and the engine tick it ran at.
    last: Option<(u64, StepReport)>,
    /// Reused for each step's events.
    events: Events,
    biting: Biting,
    /// Counters for `elementa_info` (not hashed: they say what was done, never decide it).
    acts_applied: u64,
    acts_failed: u64,
    acts_dropped: u64,
    told: u64,
    untold: u64,
    restarts: u64,
    /// Wall-clock milliseconds of recent ticks (this machine's figure, for `elementa_info`).
    step_ms: VecDeque<f64>,
    /// The simulation is lent to the modules' calls (read by `Cx::element`).
    lent: bool,
    /// Burnt-out things waiting to be destroyed or charred (lowest id first, a tick's ceiling at
    /// a time).
    doomed: BTreeSet<u64>,
    /// Things fire destroyed (bounded): one brought back comes back burnt out.
    destroyed: BTreeSet<u64>,
    /// Destroyed, charred, and refused by the reserved-data rules, all told.
    pub destroyed_count: u64,
    pub charred_count: u64,
    pub destroy_refused: u64,
    /// Predictions in flight (`elementa_check`): kept across a reset, each answers about the
    /// state it was asked from.
    pub checks: crate::elementa_tools::Checks,
}

/// What a save's `elementa` section holds, parsed (on a worker) and checked.
pub struct Restored {
    pub sim: Box<Elementa>,
    pub pending: Vec<Asked>,
    pub doomed: BTreeSet<u64>,
    pub destroyed: BTreeSet<u64>,
}

fn decode(e: DecodeError) -> crate::savegame::SaveError {
    crate::savegame::SaveError::new("bad_save", format!("the save's elementa section is damaged: {e}")).in_section("elementa").at(e.offset).with("field", e.field.as_str())
}

fn kind_code(k: ActKind) -> u8 {
    match k {
        ActKind::Ignite => 0,
        ActKind::Chill => 1,
        ActKind::Wet => 2,
    }
}

fn kind_of(c: u8) -> Option<ActKind> {
    [ActKind::Ignite, ActKind::Chill, ActKind::Wet].get(usize::from(c)).copied()
}

impl Host {
    /// Forgets everything (a new world).
    pub fn reset(&mut self) {
        let checks = std::mem::take(&mut self.checks);
        *self = Host::default();
        self.checks = checks;
    }

    /// Whether anything runs.
    pub fn is_active(&self) -> bool {
        self.sim.is_some()
    }

    /// The simulation (`None` while nothing runs, or while it is lent to the modules).
    pub fn sim(&self) -> Option<&Elementa> {
        self.sim.as_deref()
    }

    /// Tracked things waiting for room under the node limit.
    pub fn waiting(&self) -> &BTreeSet<u64> {
        &self.waiting
    }

    /// Things not tracked because their `element` is wrong.
    pub fn problems(&self) -> &BTreeMap<u64, Json> {
        &self.problems
    }

    /// The acts waiting for the next tick.
    pub fn pending(&self) -> &[Asked] {
        &self.pending
    }

    /// The last step's report and the tick it ran at.
    pub fn last(&self) -> Option<&(u64, StepReport)> {
        self.last.as_ref()
    }

    /// The state's hash: the crate's, with the acts still waiting (`None` while nothing runs).
    pub fn hash(&self) -> Option<u64> {
        let sim = self.sim.as_ref()?;
        if self.pending.is_empty() && self.doomed.is_empty() && self.destroyed.is_empty() {
            return Some(sim.hash());
        }
        let mut h = StableHasher::with_seed(0x656c_6d65_6e74_6163);
        h.write_u64(sim.hash());
        h.write_u64(self.pending.len() as u64);
        for a in &self.pending {
            write_act(&mut h, a);
        }
        for set in [&self.doomed, &self.destroyed] {
            h.write_u64(set.len() as u64);
            for id in set {
                h.write_u64(*id);
            }
        }
        Some(h.finish())
    }

    /// Lends the simulation to the modules' calls (`Cx::element` reads it).
    pub fn lend(&mut self) -> Option<Box<Elementa>> {
        let s = self.sim.take();
        self.lent = s.is_some();
        s
    }

    /// Takes the simulation back from the modules' calls.
    pub fn give_back(&mut self, sim: Option<Box<Elementa>>) {
        if self.lent {
            self.sim = sim;
            self.lent = false;
        }
    }

    /// Queues acts the modules asked for (committed calls only), for the next tick: past
    /// [`MAX_PENDING_ACTS`] waiting, the rest are dropped and counted.
    pub fn queue(&mut self, acts: Vec<Asked>) {
        for a in acts {
            if self.pending.len() >= MAX_PENDING_ACTS {
                self.acts_dropped += 1;
                specula_core::trace_event!(&ELEMENTA, Warn, "elementa.act_dropped", kind = a.kind.name(), waiting = self.pending.len() as u64, why = "64 acts already wait for the next tick");
            } else {
                self.pending.push(a);
            }
        }
    }

    /// The config that runs now (the simulation's, else the one a new one would start with).
    pub fn config(&self) -> Config {
        match (&self.sim, &self.base) {
            (Some(s), _) => s.config().clone(),
            (None, Some(c)) => c.clone(),
            (None, None) => Config::default(),
        }
    }

    /// Reads the project's `elements.json` from the store when it changed. A new config starts
    /// the simulation again (from the world, at this tick).
    fn follow_file(&mut self, world: &World, hz: u32) {
        let hash = world.files().get(FILE).map(|f| f.hash);
        if self.file_seen && hash == self.file {
            return;
        }
        let now = world.files().get(FILE).map(|f| (f.hash, std::sync::Arc::clone(&f.text)));
        let first = !self.file_seen;
        self.file_seen = true;
        self.file = hash;
        let next = match &now {
            None => Ok(Config::default()),
            Some((_, text)) => parse_config(text).and_then(|c| Elementa::new(c.clone(), hz, SEED).map(|_| c)),
        };
        match next {
            Ok(c) => {
                self.config_problem = None;
                if self.base.as_ref() != Some(&c) {
                    self.base = Some(c);
                    if let Some(old) = self.sim.take() {
                        // A new config: the simulation starts again from the world.
                        let burning = old.burning();
                        self.restarts += 1;
                        self.synced = None;
                        specula_core::trace_event!(&ELEMENTA, Warn, "elementa.restarted", burning_lost = u64::from(burning), nodes = old.nodes().len() as u64, why = "elements.json changed: Elementa starts again from the world");
                    }
                } else if first {
                    self.base = Some(c);
                }
            }
            Err(e) => {
                specula_core::trace_event!(&ELEMENTA, Warn, "elementa.config_refused", code = e.code, message = e.message.as_str());
                let mut p = e.to_json();
                p.set("file", Json::from(FILE));
                p.set("note", Json::from("what ran before goes on (the built-in config if nothing did)"));
                self.config_problem = Some(p);
                if self.base.is_none() {
                    self.base = Some(Config::default());
                }
            }
        }
    }

    /// Makes the simulation, when there is something to track or a file names the elements.
    fn ensure_sim(&mut self, hz: u32) -> bool {
        if self.sim.is_some() {
            return true;
        }
        let config = self.config();
        match Elementa::new(config, hz, SEED) {
            Ok(s) => {
                self.sim = Some(Box::new(s));
                true
            }
            Err(e) => {
                if self.config_problem.is_none() {
                    specula_core::trace_event!(&ELEMENTA, Warn, "elementa.config_refused", code = e.code, message = e.message.as_str());
                    self.config_problem = Some(e.to_json());
                }
                false
            }
        }
    }

    fn note_problem(&mut self, id: u64, p: Json) {
        if self.problems.len() >= MAX_PROBLEMS && !self.problems.contains_key(&id) {
            self.problems_more += 1;
            return;
        }
        self.problems.insert(id, p);
    }

    /// Syncs Elementa with what changed in the world since the last sync (or everything).
    fn sync(&mut self, world: &World, generation: u64, hz: u32) {
        let epoch = world.draw_epoch();
        let changed: Option<Vec<u64>> = match self.synced {
            Some((g, e)) if g == generation => world.draw_changes_since(e).map(|it| it.collect()),
            _ => None,
        };
        let room_now = self.sim.as_ref().map_or(1, |s| (s.config().limits.nodes as usize).saturating_sub(s.nodes().len()));
        if changed.as_ref().is_some_and(Vec::is_empty) && (self.waiting.is_empty() || room_now == 0) {
            // Nothing changed, and nothing waiting can come in: nothing to do (no walk at all).
            self.synced = Some((generation, epoch));
            return;
        }
        let config = self.config();
        let (ids, full) = match changed {
            Some(mut ids) => {
                ids.sort_unstable();
                ids.dedup();
                (ids, false)
            }
            None => {
                // The first sync, after a load or a restart, or a change record that doesn't
                // reach back: every entity (what the result depends on is the world and the
                // nodes, never which of the two ways ran).
                self.waiting.clear();
                self.problems.clear();
                self.problems_more = 0;
                (world.persistent_entities().map(|e| e.id).collect(), true)
            }
        };
        let mut removes: Vec<u64> = Vec::new();
        let mut moves: Vec<(u64, Want)> = Vec::new();
        let mut adds: Vec<(u64, Want)> = Vec::new();
        let mut members: BTreeSet<u64> = BTreeSet::new();
        for &id in &ids {
            let want = world.get(id).map(|e| member(&config, e));
            let node = self.sim.as_ref().and_then(|s| s.node(id)).map(|n| (n.material, bits(n.center), bits(n.half)));
            match want {
                None | Some(Ok(None)) => {
                    self.problems.remove(&id);
                    self.waiting.remove(&id);
                    if node.is_some() {
                        removes.push(id);
                    }
                }
                Some(Err(p)) => {
                    self.waiting.remove(&id);
                    self.note_problem(id, p);
                    if node.is_some() {
                        removes.push(id);
                    }
                }
                Some(Ok(Some(w))) => {
                    members.insert(id);
                    self.problems.remove(&id);
                    match node {
                        Some((m, c, h)) if m == w.material => {
                            if c != bits(w.center) || h != bits(w.half) {
                                moves.push((id, w));
                            }
                        }
                        Some(_) => {
                            removes.push(id);
                            adds.push((id, w));
                        }
                        None => adds.push((id, w)),
                    }
                }
            }
        }
        if full {
            // Nodes whose entity is gone or no longer tracked.
            if let Some(s) = &self.sim {
                removes.extend(s.nodes().iter().map(|n| n.id).filter(|id| !members.contains(id)));
            }
            removes.sort_unstable();
            removes.dedup();
        }
        if !adds.is_empty() && !self.ensure_sim(hz) {
            return;
        }
        self.synced = Some((generation, epoch));
        let Some(sim) = self.sim.as_mut() else { return };
        // 1. Removes, by id.
        for id in &removes {
            sim.remove(*id);
        }
        // 2. Moves, by id (a move the crate refuses takes the thing out, with why).
        let mut refused_moves = Vec::new();
        for (id, w) in &moves {
            if let Err(e) = sim.move_node(*id, w.center, w.half) {
                sim.remove(*id);
                refused_moves.push((*id, e.to_json()));
            }
        }
        // 3. Adds: the new and the waiting together, lowest ids first while there is room.
        let room = (sim.config().limits.nodes as usize).saturating_sub(sim.nodes().len());
        let was_waiting = !self.waiting.is_empty();
        let mut take: Vec<NodeDesc> = Vec::new();
        let mut waits: BTreeSet<u64> = BTreeSet::new();
        if room == 0 {
            // No room: the new wait with the others (nothing waiting is looked at).
            waits = std::mem::take(&mut self.waiting);
            waits.extend(adds.iter().map(|(id, _)| *id));
            adds.clear();
        }
        let fresh: BTreeSet<u64> = adds.iter().map(|(id, _)| *id).collect();
        let mut adds_it = adds.iter().peekable();
        let mut wait_it = self.waiting.iter().copied().filter(|id| !fresh.contains(id)).peekable();
        loop {
            let next = match (adds_it.peek(), wait_it.peek()) {
                (Some((a, _)), Some(b)) => *a < *b,
                (Some(_), None) => true,
                (None, Some(_)) => false,
                (None, None) => break,
            };
            if next {
                let (id, w) = adds_it.next().expect("peeked");
                if take.len() < room {
                    take.push(w.desc_after(*id, &self.destroyed));
                } else {
                    waits.insert(*id);
                }
            } else {
                let id = wait_it.next().expect("peeked");
                if take.len() < room {
                    // Unchanged since it was found: it is still what it was.
                    if let Some(Ok(Some(w))) = world.get(id).map(|e| member(&config, e)) {
                        take.push(w.desc_after(id, &self.destroyed));
                    }
                } else {
                    waits.insert(id);
                }
            }
        }
        if !take.is_empty() && sim.add_many(&take).is_err() {
            // (Never expected: every box was checked first. One at a time, so that one wrong
            // thing leaves the rest tracked.)
            for d in take {
                let id = d.id;
                if let Err(e) = sim.add(d) {
                    refused_moves.push((id, e.to_json()));
                }
            }
        }
        self.waiting = waits;
        for (id, p) in refused_moves {
            self.note_problem(id, p);
        }
        if !self.waiting.is_empty() && !was_waiting {
            let limit = self.sim.as_ref().map_or(0, |s| s.config().limits.nodes);
            specula_core::trace_event!(&ELEMENTA, Warn, "elementa.node_limit", waiting = self.waiting.len() as u64, limit = u64::from(limit), why = "more things are tracked than limits.nodes: the lowest ids are in, the rest wait for room");
        }
        self.biting.nodes = !self.waiting.is_empty();
    }

    /// One tick (after physics): the file, the change feed, the wind, the acts asked for, the
    /// step. Returns the events to tell the rules (at the next tick), in the step's order.
    pub fn tick(&mut self, world: &World, generation: u64, hz: u32, tick: u64) -> Vec<(&'static str, Value)> {
        if self.lent {
            // (Never: the modules' calls give it back before the tick goes on.)
            return Vec::new();
        }
        let started = std::time::Instant::now();
        self.follow_file(world, hz);
        if self.sim.is_none() && (self.file.is_some() || !self.pending.is_empty()) {
            self.ensure_sim(hz);
        }
        self.sync(world, generation, hz);
        let Some(sim) = self.sim.as_mut() else {
            // Nothing runs: acts reach nothing.
            self.acts_dropped += self.pending.len() as u64;
            self.pending.clear();
            return Vec::new();
        };
        // The world's wind (world_env.wind: strength 1 is 4 m/s, along its horizontal direction).
        let w = world.env().light.wind;
        let flat = Vec3::new(w.direction[0], 0.0, w.direction[2]);
        let len = flat.length();
        let speed = (w.strength * 4.0).clamp(0.0, specula_elementa::sim::MAX_WIND);
        let wind = if len > 1e-6 && speed.is_finite() && speed > 0.0 { flat * (speed / len) } else { Vec3::ZERO };
        if bits(wind) != bits(sim.wind()) {
            let _ = sim.set_wind(wind);
        }
        // The acts asked for since the last tick, in order.
        for a in std::mem::take(&mut self.pending) {
            match sim.act(a.act()) {
                Ok(_) => self.acts_applied += 1,
                Err(e) => {
                    self.acts_failed += 1;
                    specula_core::trace_event!(&ELEMENTA, Debug, "elementa.act_refused", kind = a.kind.name(), code = e.code, message = e.message.as_str());
                }
            }
        }
        let r = *sim.step();
        sim.swap_events(&mut self.events);
        // What burnt out of a material fire destroys or chars waits for it (its fate decided
        // when it is taken: a thing marked fireproof by then is spared).
        for e in self.events.list.iter().filter(|e| e.kind == EventKind::Burnt) {
            let burnt = sim.node(e.id).and_then(|n| sim.config().materials.get(usize::from(n.material))).map_or(Burnt::Kept, |m| m.burnt);
            if burnt != Burnt::Kept && self.doomed.len() < MAX_DOOMED {
                self.doomed.insert(e.id);
            }
        }
        let crowded = if r.grid_updated { Some(sim.crowded_cells()) } else { None };
        let h = sim.hash();
        let limits = sim.config().limits;
        self.last = Some((tick, r));
        if self.hashes.len() == HASHES {
            self.hashes.pop_front();
        }
        self.hashes.push_back((tick, h));
        // Traces when a limit starts or stops biting (never a print; nothing feeds back).
        let work = r.spread && (r.deferred > 0 || r.truncated > 0);
        if r.spread && work != self.biting.work {
            self.biting.work = work;
            if work {
                specula_core::trace_event!(&ELEMENTA, Warn, "elementa.work_limit", deferred = u64::from(r.deferred), truncated = u64::from(r.truncated), work = u64::from(r.work), limit = u64::from(limits.work));
            } else {
                specula_core::trace_event!(&ELEMENTA, Info, "elementa.work_limit_ended", work = u64::from(r.work), limit = u64::from(limits.work));
            }
        }
        let burning = r.spread && r.waiting > 0;
        if r.spread && burning != self.biting.burning {
            self.biting.burning = burning;
            if burning {
                specula_core::trace_event!(&ELEMENTA, Warn, "elementa.burning_limit", waiting = u64::from(r.waiting), burning = u64::from(r.burning), limit = u64::from(limits.burning));
            } else {
                specula_core::trace_event!(&ELEMENTA, Info, "elementa.burning_limit_ended", burning = u64::from(r.burning), limit = u64::from(limits.burning));
            }
        }
        if let Some((cells, most)) = crowded {
            if cells != self.biting.crowded {
                if cells > 0 {
                    specula_core::trace_event!(&ELEMENTA, Warn, "elementa.crowded_cells", cells = u64::from(cells), most_in_a_cell = u64::from(most), why = "no ember can land in a cell holding more things than the work limit can look at: a smaller cell_m or a larger limits.work");
                }
                self.biting.crowded = cells;
            }
        }
        let told = self.told_events(world, tick);
        if self.step_ms.len() == TIMES {
            self.step_ms.pop_front();
        }
        self.step_ms.push_back(started.elapsed().as_secs_f64() * 1000.0);
        told
    }

    /// The step's events as the rules hear them: `element` with `kind`, at most [`MAX_TOLD`],
    /// and past that one `more` with the counts by kind (including the crate's own overflow).
    fn told_events(&mut self, world: &World, tick: u64) -> Vec<(&'static str, Value)> {
        let mut out = Vec::new();
        if self.events.is_empty() {
            return out;
        }
        let kind_word = |k: EventKind| k.name().trim_start_matches("element.");
        let mut more = [0u64; 5];
        for ev in &self.events.list {
            if out.len() >= MAX_TOLD {
                more[ev.kind as usize] += 1;
                continue;
            }
            let at = ev.at - offset();
            let mut v = Value::map()
                .with("kind", kind_word(ev.kind))
                .with("id", ev.id)
                .with("entity", world.path_of(ev.id).as_str())
                .with("at", Value::from([at.x, at.y, at.z]))
                .with("tick", tick);
            if let Some(by) = ev.by {
                v = v.with("by", by.name());
            }
            if ev.kind == EventKind::Burnt {
                // What fire does with it next (`gone`, `charred`, or `kept`), told with the burning out.
                let burnt = self.sim.as_ref().and_then(|s| s.node(ev.id).and_then(|n| s.config().materials.get(usize::from(n.material)))).map_or(Burnt::Kept, |m| m.burnt);
                v = v.with("then", fate(world, burnt, ev.id).name());
            }
            out.push(("element", v));
        }
        for (k, n) in self.events.unnamed.iter().enumerate() {
            more[k] += u64::from(*n);
        }
        if more.iter().any(|n| *n > 0) {
            let mut counts = Value::map();
            for k in specula_elementa::sim::EVENT_KINDS {
                if more[k as usize] > 0 {
                    counts = counts.with(kind_word(k), more[k as usize]);
                }
            }
            out.push(("element", Value::map().with("kind", "more").with("counts", counts).with("tick", tick)));
        }
        out
    }

    /// The burnt-out things to destroy or char this tick: at most [`MAX_DESTROY_PER_TICK`],
    /// lowest id first, each with its fate now (spared and vanished ones leave the queue).
    pub fn take_doomed(&mut self, world: &World) -> Vec<(u64, Fate)> {
        let Some(sim) = self.sim.as_ref() else { return Vec::new() };
        let taken: Vec<u64> = self.doomed.iter().copied().take(MAX_DESTROY_PER_TICK).collect();
        let mut out = Vec::with_capacity(taken.len());
        for id in taken {
            self.doomed.remove(&id);
            let burnt = sim.node(id).and_then(|n| sim.config().materials.get(usize::from(n.material))).map_or(Burnt::Kept, |m| m.burnt);
            let f = fate(world, burnt, id);
            if f != Fate::Spared {
                out.push((id, f));
            }
        }
        out
    }

    /// A thing fire deleted: kept by id (bounded), so that one brought back returns burnt out.
    pub fn note_destroyed(&mut self, id: u64) {
        self.destroyed.insert(id);
        while self.destroyed.len() > MAX_DESTROYED_KEPT {
            self.destroyed.pop_first();
        }
        self.destroyed_count += 1;
    }

    /// What a prediction destroys, decided from the world now ([`Doom`]).
    pub fn doom(&self, world: &World) -> Doom {
        let mut fates = BTreeMap::new();
        if let Some(sim) = &self.sim {
            for n in sim.nodes() {
                let burnt = sim.config().materials.get(usize::from(n.material)).map_or(Burnt::Kept, |m| m.burnt);
                if burnt == Burnt::Kept {
                    continue;
                }
                let f = fate(world, burnt, n.id);
                let below = if f == Fate::Gone { tracked_below(world, sim, n.id) } else { Vec::new() };
                fates.insert(n.id, (f, below));
            }
        }
        Doom { fates, doomed: self.doomed.clone() }
    }

    /// Counts what was told and what found no room (for `elementa_info`).
    pub fn note_told(&mut self, told: u64, untold: u64) {
        self.told += told;
        self.untold += untold;
    }

    /// The section a save keeps (`None` while nothing runs).
    pub fn save_section(&self) -> Option<Vec<u8>> {
        let sim = self.sim.as_ref()?;
        let inner = sim.save();
        let mut w = ByteWriter::with_capacity(inner.len() + 32 + self.pending.len() * 32);
        w.u32(SECTION_VERSION);
        w.blob(&inner);
        w.len_u32(self.pending.len());
        for a in &self.pending {
            w.u8(kind_code(a.kind));
            match a.target {
                Target::Node(id) => {
                    w.u8(0);
                    w.u64(id);
                }
                Target::Sphere { at, radius } => {
                    w.u8(1);
                    w.vec3(at);
                    w.f32(radius);
                }
            }
            w.f32(a.amount);
        }
        for set in [&self.doomed, &self.destroyed] {
            w.len_u32(set.len());
            for id in set {
                w.u64(*id);
            }
        }
        Some(w.into_bytes())
    }

    /// Reads and checks a save's section (any thread): the crate's own checks of its section,
    /// and each waiting act's. A damaged section is a structured error, never a panic or a hang.
    pub fn parse_section(bytes: &[u8]) -> Result<Restored, crate::savegame::SaveError> {
        let mut r = ByteReader::new(bytes);
        let version = r.u32("version").map_err(decode)?;
        if version != SECTION_VERSION {
            return Err(crate::savegame::SaveError::new("unsupported_version", format!("the save's elementa section is version {version}; this engine reads {SECTION_VERSION}"))
                .in_section("elementa")
                .with("version", version));
        }
        let inner = r.blob("elementa", crate::savegame::MAX_SECTION_BYTES).map_err(decode)?;
        let sim = Elementa::load(inner).map_err(|e| {
            let mut s = crate::savegame::SaveError::new("bad_save", format!("the save's elementa state doesn't load: {}", e.message)).in_section("elementa");
            s = s.with("cause", e.to_json());
            s
        })?;
        let n = r.count("acts", MAX_PENDING_ACTS, 1 + 1 + 8 + 4).map_err(decode)?;
        let mut pending = Vec::with_capacity(n);
        for i in 0..n {
            let bad = |m: String| crate::savegame::SaveError::new("bad_save", format!("the save's elementa section, act {i}: {m}")).in_section("elementa");
            let kind = kind_of(r.u8("acts.kind").map_err(decode)?).ok_or_else(|| bad("an unknown kind".into()))?;
            let target = match r.u8("acts.target").map_err(decode)? {
                0 => Target::Node(r.u64("acts.id").map_err(decode)?),
                1 => {
                    let at = r.vec3("acts.at").map_err(decode)?;
                    let radius = r.f32("acts.radius").map_err(decode)?;
                    Target::Sphere { at, radius }
                }
                t => return Err(bad(format!("an unknown target {t}"))),
            };
            let amount = r.f32("acts.amount").map_err(decode)?;
            pending.push(Asked::check(kind, target, amount).map_err(bad)?);
        }
        let mut sets = [BTreeSet::new(), BTreeSet::new()];
        for (k, (field, most)) in [("doomed", MAX_DOOMED), ("destroyed", MAX_DESTROYED_KEPT)].into_iter().enumerate() {
            let n = r.count(field, most, 8).map_err(decode)?;
            let mut last = None;
            for _ in 0..n {
                let id = r.u64(field).map_err(decode)?;
                if last.is_some_and(|l| l >= id) {
                    return Err(crate::savegame::SaveError::new("bad_save", format!("the save's elementa section: the {field} ids must rise")).in_section("elementa"));
                }
                last = Some(id);
                sets[k].insert(id);
            }
        }
        r.finish().map_err(decode)?;
        let [doomed, destroyed] = sets;
        Ok(Restored { sim: Box::new(sim), pending, doomed, destroyed })
    }

    /// Puts a save's state in place (after the world was replaced: the reset has run). The
    /// project's file is followed from here on as it is now: the save's own config runs until
    /// the file changes. Returns a note when the two differ.
    pub fn restore(&mut self, r: Option<Restored>, world: &World) -> Option<Json> {
        self.reset();
        // (A save from before Elementa, or of a world where nothing ran: it starts from the
        // world at the first tick, as the saving run would have.)
        let r = r?;
        let now = world.files().get(FILE).map(|f| (f.hash, std::sync::Arc::clone(&f.text)));
        self.file_seen = true;
        self.file = now.as_ref().map(|(h, _)| *h);
        let file_config = now.as_ref().map_or_else(|| Ok(Config::default()), |(_, t)| parse_config(t));
        let saved = r.sim.config().clone();
        let note = match &file_config {
            Ok(c) if *c == saved => None,
            _ => Some(Json::obj([
                ("note", Json::from("the save's elements config differs from the project's elements.json: the save's runs, as the saving run did, until the file changes")),
                ("saved_config_hash", Json::from(format!("{:016x}", saved.hash()))),
                ("file_config_hash", file_config.as_ref().map_or(Json::Null, |c| Json::from(format!("{:016x}", c.hash())))),
            ])),
        };
        self.base = Some(saved);
        self.sim = Some(r.sim);
        self.pending = r.pending;
        self.doomed = r.doomed;
        self.destroyed = r.destroyed;
        note
    }

    /// `elementa_info`'s answer (bounded: a few KB).
    pub fn info_json(&self, world: &World, list: Option<(&str, u64, usize)>) -> Json {
        let config = self.config();
        let w = config.worst_case();
        let mut out = vec![
            ("active", Json::from(self.sim.is_some())),
            // (The store's file, whether or not a tick has read it yet.)
            ("config", Json::from(if world.files().contains_key(FILE) { FILE } else { "built-in (no elements.json)" })),
        ];
        if let Some(p) = &self.config_problem {
            out.push(("config_problem", p.clone()));
        }
        out.push(("offset_m", Json::from(OFFSET)));
        out.push((
            "limits",
            Json::obj([
                ("nodes", Json::from(config.limits.nodes)),
                ("burning", Json::from(config.limits.burning)),
                ("work", Json::from(config.limits.work)),
                ("cell_m", Json::from(config.cell_m)),
                ("reach_m", Json::from(config.reach_m)),
                ("spread_hz", Json::from(config.spread_hz)),
            ]),
        ));
        out.push((
            "worst_case",
            Json::obj([
                ("ops_per_step", Json::from(w.ops_per_step)),
                ("grid_ops", Json::from(w.grid_ops)),
                ("act_ops", Json::from(w.act_ops)),
                ("call_ops", Json::from(w.call_ops)),
                ("query_lookups", Json::from(w.query_lookups)),
                ("tick_ops_64_acts", Json::from(w.tick_ops(64, 0))),
                ("note", Json::from("counted bounds, the same on every machine")),
            ]),
        ));
        if let Some(sim) = &self.sim {
            let count = |p: Phase| sim.nodes().iter().filter(|n| n.phase == p).count();
            let (crowded, most) = sim.crowded_cells();
            out.push(("tick", Json::from(sim.tick())));
            out.push(("nodes", Json::from(sim.nodes().len())));
            out.push(("burning", Json::from(count(Phase::Burning))));
            out.push(("burnt", Json::from(count(Phase::Burnt))));
            out.push(("frozen", Json::from(count(Phase::Frozen))));
            let wind = sim.wind();
            out.push(("wind_m_s", Json::arr([Json::from(wind.x), Json::from(wind.y), Json::from(wind.z)])));
            out.push(("ambient", Json::from(sim.ambient())));
            out.push(("crowded_cells", Json::from(crowded)));
            out.push(("most_in_a_cell", Json::from(most)));
            let n = sim.nodes().len() as u64;
            out.push(("moving_grid_ops_1_percent", Json::from(sim.moving_grid_ops(n.div_ceil(100) * u64::from(sim.ticks_per_step())))));
            out.push(("pending_grid_ops", Json::from(sim.pending_grid_ops())));
            out.push(("hash", Json::from(format!("{:016x}", self.hash().unwrap_or(0)))));
        }
        out.push(("waiting_for_room", Json::from(self.waiting.len())));
        out.push((
            "limits_biting",
            Json::obj([
                ("work", Json::from(self.biting.work)),
                ("burning", Json::from(self.biting.burning)),
                ("nodes", Json::from(self.biting.nodes)),
            ]),
        ));
        if let Some((tick, r)) = &self.last {
            out.push((
                "last_step",
                Json::obj([
                    ("tick", Json::from(*tick)),
                    ("spread", Json::from(r.spread)),
                    ("ops", Json::from(r.ops())),
                    ("calls_ops", Json::from(r.calls_ops)),
                    ("work", Json::from(r.work)),
                    ("cells", Json::from(r.cells)),
                    ("lookups", Json::from(r.lookups)),
                    ("checks", Json::from(r.checks)),
                    ("grid_ops", Json::from(r.grid_ops)),
                    ("processed", Json::from(r.processed)),
                    ("deferred", Json::from(r.deferred)),
                    ("truncated", Json::from(r.truncated)),
                    ("waiting", Json::from(r.waiting)),
                    ("embers", Json::from(r.embers)),
                    ("embers_dropped", Json::from(r.embers_dropped)),
                    ("events", Json::from(r.events)),
                ]),
            ));
        }
        if !self.step_ms.is_empty() {
            let most = self.step_ms.iter().copied().fold(0.0, f64::max);
            let last = self.step_ms.back().copied().unwrap_or(0.0);
            out.push((
                "this_machine",
                Json::obj([
                    ("last_tick_ms", Json::from((last * 1000.0).round() / 1000.0)),
                    ("most_ms_recent", Json::from((most * 1000.0).round() / 1000.0)),
                    ("note", Json::from("wall time on this machine, of the last 64 ticks: a reading, not a result")),
                ]),
            ));
        }
        out.push((
            "acts",
            Json::obj([
                ("pending", Json::from(self.pending.len())),
                ("applied", Json::from(self.acts_applied)),
                ("refused", Json::from(self.acts_failed)),
                ("dropped", Json::from(self.acts_dropped)),
            ]),
        ));
        out.push(("events", Json::obj([("told", Json::from(self.told)), ("no_room", Json::from(self.untold))])));
        out.push((
            "fire_destroys",
            Json::obj([
                ("waiting", Json::from(self.doomed.len())),
                ("destroyed", Json::from(self.destroyed_count)),
                ("charred", Json::from(self.charred_count)),
                ("refused", Json::from(self.destroy_refused)),
                ("most_a_tick", Json::from(MAX_DESTROY_PER_TICK)),
            ]),
        ));
        if self.restarts > 0 {
            out.push(("restarts", Json::from(self.restarts)));
        }
        let shown: Vec<Json> = self
            .problems
            .iter()
            .take(8)
            .map(|(id, p)| {
                let mut p = p.clone();
                p.set("id", Json::from(*id));
                p.set("entity", Json::from(world.path_of(*id)));
                p
            })
            .collect();
        out.push(("problems", Json::from(self.problems.len() as u64 + self.problems_more)));
        if !shown.is_empty() {
            out.push(("problems_first", Json::Arr(shown)));
        }
        if let (Some(sim), Some((which, after, limit))) = (&self.sim, list) {
            let phase = match which {
                "burning" => Some(Phase::Burning),
                "burnt" => Some(Phase::Burnt),
                "frozen" => Some(Phase::Frozen),
                "intact" => Some(Phase::Intact),
                _ => None,
            };
            let mut items = Vec::new();
            let mut next = None;
            for n in sim.nodes().iter().filter(|n| n.id >= after && phase.is_none_or(|p| n.phase == p)) {
                if items.len() == limit {
                    next = Some(n.id);
                    break;
                }
                items.push(node_json(sim, n.id, world));
            }
            out.push(("list", Json::obj([("which", Json::from(which)), ("items", Json::Arr(items)), ("next_after", next.map_or(Json::Null, Json::from))])));
        }
        Json::obj(out)
    }
}

fn write_act(h: &mut StableHasher, a: &Asked) {
    h.write_u8(kind_code(a.kind));
    match a.target {
        Target::Node(id) => {
            h.write_u8(0);
            h.write_u64(id);
        }
        Target::Sphere { at, radius } => {
            h.write_u8(1);
            h.write_f32(at.x);
            h.write_f32(at.y);
            h.write_f32(at.z);
            h.write_f32(radius);
        }
    }
    h.write_f32(a.amount);
}

/// One node as tools show it: its state, in world coordinates.
pub fn node_json(sim: &Elementa, id: u64, world: &World) -> Json {
    let Some(n) = sim.node(id) else { return Json::Null };
    let c = n.center - offset();
    let material = sim.config().materials.get(usize::from(n.material)).map_or("?", |m| m.name.as_str());
    let r = |v: f32| Json::from((f64::from(v) * 1.0e4).round() / 1.0e4);
    Json::obj([
        ("id", Json::from(id)),
        ("entity", Json::from(world.path_of(id))),
        ("material", Json::from(material)),
        ("phase", Json::from(n.phase.name())),
        ("heat", r(n.heat)),
        ("fuel_s", r(n.fuel)),
        ("wet", r(n.wet)),
        ("for_ticks", Json::from(sim.tick().saturating_sub(n.since))),
        ("center", Json::arr([r(c.x), r(c.y), r(c.z)])),
        ("half", Json::arr([r(n.half.x), r(n.half.y), r(n.half.z)])),
    ])
}

/// One node as a module reads it (`Cx::element`): `Null` when the thing is not tracked.
pub fn node_value(sim: Option<&Elementa>, id: u64) -> Value {
    let Some(sim) = sim else { return Value::Null };
    let Some(n) = sim.node(id) else { return Value::Null };
    let material = sim.config().materials.get(usize::from(n.material)).map_or("?", |m| m.name.as_str());
    Value::map()
        .with("id", id)
        .with("material", material)
        .with("phase", n.phase.name())
        .with("heat", n.heat)
        .with("fuel_s", n.fuel)
        .with("wet", n.wet)
        .with("for_ticks", sim.tick().saturating_sub(n.since))
}

/// The act a spawned `fire` with `spread: true` makes in Elementa (EFFECTUS.md, "Cosmetic and
/// behaviour": an entry starts a behaviour only when asked): an ignite at the effect's place,
/// over its radius, with the entry's heat (0..1; the entry's `heat` argument, 1 when it has
/// none). Its numbers are checked as a module's would be.
pub fn fire_spread_act(at: Vec3, radius: f32, heat: f32) -> Result<Asked, String> {
    let radius = radius.clamp(0.05, specula_elementa::sim::MAX_ACT_RADIUS);
    Asked::check(ActKind::Ignite, Target::Sphere { at, radius }, heat.clamp(0.01, 1.0))
}

impl crate::Engine {
    /// Elementa's tick (after physics): the change feed, the acts, the step; what it has to
    /// tell the rules is heard at the next tick, as physics' events are.
    pub(crate) fn elementa_tick(&mut self) {
        let _z = specula_core::profile::zone("elementa");
        let tick = self.clock.tick();
        let mut told = self.elementa.tick(&self.world, self.world_generation, self.clock.hz(), tick);
        // Fire destroys what burnt out (the owner's word), at this one place in the tick.
        let doomed = self.elementa.take_doomed(&self.world);
        if !doomed.is_empty() {
            told.extend(self.elementa_destroy(doomed, tick));
        }
        if told.is_empty() {
            return;
        }
        let (mut said, mut unsaid) = (0, 0);
        for (name, data) in told {
            let room = crate::logic::MAX_PENDING_EVENTS.saturating_sub(EVENTS_KEPT_FREE).saturating_sub(self.logic.pending_events());
            if room > 0 && self.logic.push_engine_event(name, data, tick) {
                said += 1;
            } else {
                unsaid += 1;
            }
        }
        self.elementa.note_told(said, unsaid);
    }

    /// Fire's own writes (`Exempt::Elementa`): each burnt-out thing deleted with what is below
    /// it, or charred, by id, each write checked for reserved data first (and refused there,
    /// traced); journaled under `elementa`, recorded in full so that `world_undo` (with `force`:
    /// the entry is Elementa's) brings a thing back, burnt out. Returns the `element` events
    /// `destroyed` to tell the rules.
    fn elementa_destroy(&mut self, doomed: Vec<(u64, Fate)>, tick: u64) -> Vec<(&'static str, Value)> {
        use crate::journal::Kind;
        use crate::world::{EntityKey, UpdateSpec};
        let mut done: Vec<(u64, String, Vec3, Fate)> = Vec::new();
        let mut refused: Vec<(u64, WorldError)> = Vec::new();
        for (fate_now, kind) in [(Fate::Gone, Kind::Delete), (Fate::Charred, Kind::Set)] {
            let ids: Vec<u64> = doomed.iter().filter(|(_, f)| *f == fate_now).map(|(id, _)| *id).collect();
            if ids.is_empty() {
                continue;
            }
            self.world.exempt(&mut self.swarm, tick, crate::write_policy::Exempt::Elementa { kind }, |wd| {
                for id in ids {
                    let Some(at) = wd.get(id).map(Entity::world_position) else { continue };
                    let path = wd.path_of(id);
                    let mark = wd.mark();
                    let wrote = match fate_now {
                        Fate::Gone => wd.delete(&EntityKey::Id(id), None).map(drop),
                        _ => wd.update(&EntityKey::Id(id), UpdateSpec { color: Some(CHAR_COLOR), add_tags: vec![CHARRED_TAG.to_owned()], ..UpdateSpec::default() }, AGENT).map(drop),
                    };
                    match wrote.and_then(|()| crate::write_policy::module_request(wd, mark)) {
                        Ok(()) => done.push((id, path, at, fate_now)),
                        Err(e) => refused.push((id, e)),
                    }
                }
            });
        }
        for (id, e) in refused {
            self.elementa.destroy_refused += 1;
            specula_core::trace_event!(&ELEMENTA, Warn, "elementa.destroy_refused", id = id, code = e.code, message = e.message.as_str());
        }
        let mut out = Vec::with_capacity(done.len());
        for (id, path, at, f) in done {
            match f {
                Fate::Gone => self.elementa.note_destroyed(id),
                _ => self.elementa.charred_count += 1,
            }
            out.push(("element", Value::map().with("kind", "destroyed").with("id", id).with("entity", path.as_str()).with("at", Value::from([at.x, at.y, at.z])).with("how", f.name()).with("tick", tick)));
        }
        out
    }

    /// The acts the modules' committed calls asked for, to Elementa's queue (applied at its
    /// next tick, in the order asked).
    pub(crate) fn elementa_take_acts(&mut self) {
        let acts = self.logic.take_acts();
        if !acts.is_empty() {
            self.elementa.queue(acts);
        }
    }

    /// Lends Elementa to the modules' calls that follow (`Cx::element` reads it).
    pub(crate) fn lend_elementa(&mut self) {
        let sim = self.elementa.lend();
        self.logic.lend_elementa(sim);
    }

    /// Takes Elementa back after the modules' calls, with the acts they asked for.
    pub(crate) fn return_elementa(&mut self) {
        let sim = self.logic.take_elementa();
        self.elementa.give_back(sim);
        self.elementa_take_acts();
    }

    /// What a spawned `fire {spread: true}` asks of Elementa: an ignite at `at` over `radius`
    /// with `heat`, applied at the next tick as a module's act is (EFFECTUS.md, the effects
    /// library's call). Refused acts are said, never applied in part.
    #[allow(dead_code, reason = "the effects library's lane (m6-effectus) calls it when a spawned fire asks to spread")]
    pub(crate) fn elementa_fire_spread(&mut self, at: Vec3, radius: f32, heat: f32) -> Result<(), String> {
        let act = fire_spread_act(at, radius, heat)?;
        self.elementa.queue(vec![act]);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
