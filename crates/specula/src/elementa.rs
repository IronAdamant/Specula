//! Elementa in the engine (docs/design/EFFECTUS.md, "Elementa in the engine"): the deterministic
//! simulation of fire, cold and wetness (`specula_elementa`) ticking with the world.
//!
//! - **What is tracked.** An entity carrying the prop `element` (`"element": "wood"`, or
//!   `{"material": "wood", "fuel_s": 90, "heat": 0.5, "wet": 0.2, "size": [1, 3, 1]}`; `false`
//!   leaves out a thing its tag would put in), or a tag the project's `elements.json` maps to a
//!   material (the tags `charred` and `fireproof`, which fire and the project put on, are never
//!   looked up). World data both: journaled, saved, hashed, written through the write policy as
//!   any prop or tag is. Its box is its world bounds (a model's is its unit box under its
//!   transform, since a model's built bounds arrive from a worker; a text's is a point, since its
//!   laid ink depends on the fonts a machine has; `size` gives a box of its own, centred on the
//!   entity); a group is a point. Transient entities are never tracked. A thing whose `element`
//!   is wrong is not tracked, and why is kept by id ([`Host::problems`]).
//! - **The config** is the project's `elements.json`, read from the project store (world data,
//!   never the disk); without one, the built-in materials and limits. A changed file starts the
//!   simulation again from the world at the next tick (a fire burning then is gone: traced).
//! - **The tick.** After physics, once each tick: the change feed (only the entities that changed
//!   since the last tick: the world's change record, or past it the entities' draw stamps and the
//!   known ids that are gone; every entity only at the first tick, after a config restart and
//!   after a wholesale replacement), fed **in one fixed order**: one batched remove, moves by id,
//!   then one `add_many` of the rest; then the world's wind; then the acts modules asked for, in
//!   the order they were asked; then the step; then fire's destruction. The same in a live run, a
//!   scripted run, a load (the save keeps what the next feed has to read) and a prediction (which
//!   shares the code that decides, [`Fire`]).
//! - **Past the node limit** nothing is refused by the crate: the lowest ids are added while
//!   there is room, the rest wait ([`Host::waiting`], kept with what each is) and are added,
//!   lowest first, as room comes (a destruction makes room for the next tick).
//! - **Fire destroys what burns out** (the owner, 2026-11-24): every node that burnt out at a step
//!   (taken from the simulation's state, however many) whose material is not `kept` waits, by id;
//!   lowest id first, they are deleted (`gone`, with what is below them) or charred through the
//!   write policy (`Exempt::Elementa`), at most [`MAX_DESTROY_PER_TICK`] things and
//!   [`MAX_TAKEN_PER_TICK`] entities a tick, the things below a deleted one counted, until none
//!   is left. One with more below it than a tick takes goes over several ticks, what has nothing
//!   below it first (the deepest first, lowest id first at each depth), and waits with the doomed
//!   (hashed and saved) until it goes itself.
//!   What happened is told to the rules at the next tick as the engine event `element` with
//!   `kind` (`ignited`, `burnt`, `extinguished`, `frozen`, `thawed`, `destroyed`, or `more` with
//!   the counts past the ceiling): at most [`MAX_TOLD`] events a tick, `more` included.
//! - **Claims.** The simulation never reads a claim (a run, its replay, a prediction and a save
//!   agree whoever holds what). The holder of a claim may undo fire's entries on what it holds
//!   without `force`; an undone thing comes back whole: it and every tracked thing below it are
//!   tracked afresh from their world data (their own `element` numbers, else their material's),
//!   as is a charred thing whose `charred` tag is taken away. A write to `elements.json` that
//!   would start tracking things under another agent's claim is refused (`claimed`) unless a
//!   lead or the owner makes it ([`Host::check_file_claims`]).
//! - **A fixed offset** ([`OFFSET`], 5/128 m on each axis) is added to every position and act
//!   given to Elementa and taken from every place it reports, so that a world on whole or half
//!   coordinates does not lay its boxes on cell boundaries, where the crate's rounding margin
//!   doubles a query's cost.
//! - **Saved** as the section `elementa`; **hashed** as one hash ([`Fire::hash`]: the crate's
//!   state with the acts waiting, the things waiting for room, the doomed and the charred), the
//!   one `world_hash`'s `elementa.state_hash` and `recent`, the desync detector, the save header,
//!   a playtest checkpoint and `elementa_check` all give.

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
/// Entities fire deletes or chars in one tick, at most, the things below a deleted one counted
/// (a deletion costs the engine thread about 10 us an entity in a release build here: 512 are
/// about 5 ms; review 2 of stage 6 measured 16,004 in one tick at 156 ms). A thing with more
/// below it than this goes over several ticks, what has nothing below it first.
pub const MAX_TAKEN_PER_TICK: usize = 512;
/// Things below a burnt-out thing looked at for a fireproof one, at most: past it, the thing is
/// charred instead of deleted (its subtree is never deleted unseen).
pub const MAX_WALK: usize = 4096;
/// Entities a walk of the whole world reads a tick, at most (the first feed, a restart, a
/// replacement): the walk goes by id, so every run, its load and its replay read the same ones at
/// the same tick, and the engine thread pays a slice a tick, never the whole world at once.
/// Sized from the walk's measured cost (EFFECTUS.md, "Elementa's budget on the engine thread"):
/// about 3.6 microseconds an entity in the test build with every cost of the tick counted (the
/// reading, the feed, the spread step that looks at what was added), so 256 a tick hold a walk
/// tick under a millisecond there and its 4 ms budget with five times to spare.
pub const WALK_PER_TICK: usize = 256;
/// Elementa's one budget on the engine thread (the lead, 2026-11-28): 4 ms of this machine's time
/// at 100,000 tracked things for every tick of it (a walk tick, a tick with nothing burning) and
/// for `elementa_info` in any state, and for a step of the claims check of an `elements.json`
/// write. Held by a speed-budget test, each figure there at five times its quiet measurement
/// where that is under 4 ms.
pub const WALK_TICK_BUDGET_MS: u64 = 4;
pub const QUIET_TICK_BUDGET_MS: u64 = 1;
pub const INFO_BUDGET_MS: u64 = 4;
pub const CLAIM_STEP_BUDGET_MS: u64 = 4;
/// Things waiting to be destroyed, and things charred, at most each (never more than are tracked).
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

/// What fire does to entity `id` that burnt out, under its material's word, and how many things
/// below it were looked at: a fireproof thing is spared; one with a fireproof thing below it, or
/// more below it than [`MAX_WALK`], is charred instead of deleted.
fn fate_walk(world: &World, burnt: Burnt, id: u64) -> (Fate, usize) {
    let Some(e) = world.get(id) else { return (Fate::Spared, 0) };
    if burnt == Burnt::Kept || fireproof(e) {
        return (Fate::Spared, 0);
    }
    if burnt == Burnt::Charred {
        return (Fate::Charred, 0);
    }
    // (Most burnable things have nothing below them: no walk and no allocation for those, so a
    // prediction's fates over a forest of 32,000 cost a read or two each on the engine thread.)
    if world.children_of(Some(id)).next().is_none() {
        return (Fate::Gone, 0);
    }
    let (mut stack, mut seen) = (vec![id], 0usize);
    while let Some(at) = stack.pop() {
        for c in world.children_of(Some(at)) {
            seen += 1;
            if seen > MAX_WALK || world.get(c).is_some_and(fireproof) {
                return (Fate::Charred, seen);
            }
            stack.push(c);
        }
    }
    (Fate::Gone, seen)
}

/// What fire does to entity `id` that burnt out ([`Fate`]).
pub fn fate(world: &World, burnt: Burnt, id: u64) -> Fate {
    fate_walk(world, burnt, id).0
}

/// What a material leaves when it burns out (a node of a material the config has not: kept).
fn burnt_of(sim: &Elementa, id: u64) -> Burnt {
    sim.node(id).and_then(|n| sim.config().materials.get(usize::from(n.material))).map_or(Burnt::Kept, |m| m.burnt)
}

/// Entities a prediction's reading of fates reads at most (its ceiling): past it, the burnable
/// things not yet read are taken as charred (kept), and the answer says so.
pub const MAX_FATE_READS: usize = 1 << 20;
/// Entities a prediction's reading of fates reads in one step of its step job (about a
/// millisecond of the engine thread).
pub const FATE_READS_PER_STEP: usize = 8_192;

/// What is below a burnable thing, as a prediction's reading found it.
#[derive(Clone, Copy, Debug, Default)]
struct Below {
    /// Entities below it, all told.
    count: usize,
    /// Something below it is fireproof.
    fireproof: bool,
    /// It is fireproof itself, and it is there.
    own_fireproof: bool,
    present: bool,
}

/// One entity of a reading's walk below a burnable thing, with the children still to read.
struct Frame {
    id: u64,
    children: Vec<u64>,
    next: usize,
    below: Below,
    /// The nearest tracked thing at or above it within the walk.
    tracked: Option<u64>,
}

/// A prediction's reading of fates (`elementa_check`'s start): every burnable tracked thing's
/// fate, from what is below it in the world. Each entity below a burnable thing is read once, a
/// burnable thing met below another giving what was read below it already, so the work is the
/// entities below burnable things (never those times the depth), in steps of a step job, to a
/// ceiling ([`MAX_FATE_READS`]).
pub struct FateReader {
    /// The burnable tracked things (nodes and waiting) by id, and what their material leaves.
    todo: Vec<(u64, Burnt)>,
    next: usize,
    /// Every tracked thing (nodes and waiting), by id.
    tracked: Vec<u64>,
    read: BTreeMap<u64, Below>,
    /// Each tracked thing found below another: the nearest tracked one above it.
    parent: BTreeMap<u64, u64>,
    walk: Vec<Frame>,
    reads: usize,
    ceiling: bool,
}

impl FateReader {
    fn new(todo: Vec<(u64, Burnt)>, tracked: Vec<u64>) -> FateReader {
        FateReader { todo, next: 0, tracked, read: BTreeMap::new(), parent: BTreeMap::new(), walk: Vec::new(), reads: 0, ceiling: false }
    }

    fn burnable(&self, id: u64) -> bool {
        self.todo.binary_search_by_key(&id, |(i, _)| *i).is_ok()
    }

    fn frame(&mut self, world: &World, id: u64, tracked: Option<u64>) -> bool {
        let Some(e) = world.get(id) else { return false };
        let children: Vec<u64> = world.children_of(Some(id)).collect();
        self.reads += 1 + children.len();
        let below = Below { own_fireproof: fireproof(e), present: true, ..Below::default() };
        self.walk.push(Frame { id, children, next: 0, below, tracked });
        true
    }

    /// Reads on, about `budget` entities; `true` once every burnable thing is read (or the
    /// ceiling is reached).
    pub fn read(&mut self, world: &World, budget: usize) -> bool {
        let stop = self.reads.saturating_add(budget);
        loop {
            if self.reads >= MAX_FATE_READS {
                self.ceiling = true;
                self.walk.clear();
                return true;
            }
            if self.reads >= stop {
                return false;
            }
            let Some(top) = self.walk.last_mut() else {
                while self.next < self.todo.len() && self.read.contains_key(&self.todo[self.next].0) {
                    self.next += 1;
                }
                let Some(&(id, _)) = self.todo.get(self.next) else { return true };
                self.next += 1;
                if !self.frame(world, id, Some(id)) {
                    self.read.insert(id, Below::default());
                }
                continue;
            };
            if top.next < top.children.len() {
                let c = top.children[top.next];
                top.next += 1;
                let above = top.tracked;
                if let Some(b) = self.read.get(&c).copied() {
                    // A burnable thing read before: what is below it is known.
                    self.reads += 1;
                    let top = self.walk.last_mut().expect("a frame");
                    top.below.count += b.count + 1;
                    top.below.fireproof |= b.fireproof || b.own_fireproof;
                    if let Some(a) = above {
                        self.parent.insert(c, a);
                    }
                    continue;
                }
                let is_tracked = self.tracked.binary_search(&c).is_ok();
                if is_tracked {
                    if let Some(a) = above {
                        self.parent.insert(c, a);
                    }
                }
                self.frame(world, c, if is_tracked { Some(c) } else { above });
            } else {
                let f = self.walk.pop().expect("a frame");
                if self.burnable(f.id) {
                    self.read.insert(f.id, f.below);
                }
                if let Some(p) = self.walk.last_mut() {
                    p.below.count += f.below.count + 1;
                    p.below.fireproof |= f.below.fireproof || f.below.own_fireproof;
                }
            }
        }
    }
}

/// Where fire's fates are decided: the live world in a run, the world as it stood when a
/// prediction began (less what fire took in it) in a prediction.
pub trait Ground {
    /// What fire does to tracked thing `id` that burnt out, its material leaving `burnt`, and
    /// how many entities that takes (a deletion: itself and everything below it; else 1).
    fn fate_of(&self, burnt: Burnt, id: u64) -> (Fate, usize);
}

impl Ground for World {
    fn fate_of(&self, burnt: Burnt, id: u64) -> (Fate, usize) {
        let (f, seen) = fate_walk(self, burnt, id);
        (f, if f == Fate::Gone { seen + 1 } else { 1 })
    }
}

/// One entity of fire's deletions in a tick, as planned ([`crate::Engine::elementa_destroy`]).
struct Planned {
    /// The doomed thing it is taken for.
    root: u64,
    /// Taken as a part of a thing larger than a tick takes.
    part: bool,
    /// The holder of the claim it lies in (`None`: unclaimed), whose entry it goes in.
    holder: Option<String>,
    parent: Option<u64>,
    /// Ancestors above it.
    depth: usize,
    /// Planned entities directly below it not yet gone.
    below: usize,
}

/// What fire takes of one doomed thing this tick ([`Fire::take_doomed`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Taken {
    pub id: u64,
    pub fate: Fate,
    /// The entities this tick takes of it: all of it (`whole`), or, for a thing with more below
    /// it than a tick takes, that many of the things below it (it stays doomed).
    pub count: usize,
    pub whole: bool,
}

/// The `n` entities a part of the deletion of `id` takes this tick: of everything below it, what
/// has nothing below it first (the deepest first, lowest id first at each depth), so that each
/// is deleted alone. Bounded by the things below a thing deleted ([`MAX_WALK`]).
pub fn part_order(world: &World, id: u64, n: usize) -> Vec<u64> {
    let mut all: Vec<(usize, u64)> = Vec::new();
    let mut level = vec![id];
    let mut depth = 0usize;
    while !level.is_empty() && all.len() <= MAX_WALK {
        depth += 1;
        let mut next = Vec::new();
        for at in level {
            for c in world.children_of(Some(at)) {
                all.push((depth, c));
                next.push(c);
            }
        }
        level = next;
    }
    all.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    all.into_iter().take(n).map(|(_, x)| x).collect()
}

/// What decides a run besides the crate's state, and the code that decides it, shared by a run
/// and a prediction so that the two cannot part: the acts waiting, the things waiting for room
/// (with what each is), the burnt-out things waiting for fire, and the things fire charred.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fire {
    /// Acts asked for and not yet given (applied at the next tick, in order).
    pub(crate) pending: Vec<Asked>,
    /// Tracked things that have no node: past the node limit, lowest ids added first as room comes.
    pub(crate) waiting: Waiting,
    /// Burnt-out things waiting to be destroyed or charred (lowest id first, a tick's ceiling at
    /// a time).
    pub(crate) doomed: IdSet,
    /// Things fire charred (a charred thing whose tag is taken away is tracked afresh).
    pub(crate) charred: IdSet,
    /// A walk of every entity under way ([`WALK_PER_TICK`] a tick, by id): `Some(after)`, the
    /// last id it read (`None`: none yet). What is past it is read when the walk gets there.
    pub(crate) walk: Option<Option<u64>>,
}

/// One id's share of a set's running sum ([`IdSet`]): a full 64-bit avalanche of the id.
fn id_share(id: u64) -> u64 {
    let mut h = StableHasher::with_seed(0x6964_7365_7473_756d);
    h.write_u64(id);
    h.finish()
}

/// One waiting thing's share of [`Waiting`]'s running sum: its id and everything it is.
fn want_share(id: u64, w: &Want) -> u64 {
    let mut h = StableHasher::with_seed(0x7761_6974_7375_6d00);
    h.write_u64(id);
    write_want(&mut h, w);
    h.finish()
}

/// A set of ids with the wrapping sum of their shares kept as it changes, so that [`Fire::hash`]
/// never walks it (the sum is order-free: why it is as safe as the ordered hash it replaced is
/// said at `specula_elementa::sim::node_hash`). Read as a `BTreeSet`; changed only through its
/// own methods, which keep the sum.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IdSet {
    set: BTreeSet<u64>,
    sum: u64,
}

impl std::ops::Deref for IdSet {
    type Target = BTreeSet<u64>;
    fn deref(&self) -> &BTreeSet<u64> {
        &self.set
    }
}

impl From<BTreeSet<u64>> for IdSet {
    fn from(set: BTreeSet<u64>) -> IdSet {
        let sum = set.iter().fold(0u64, |s, id| s.wrapping_add(id_share(*id)));
        IdSet { set, sum }
    }
}

impl IdSet {
    pub fn insert(&mut self, id: u64) -> bool {
        let new = self.set.insert(id);
        if new {
            self.sum = self.sum.wrapping_add(id_share(id));
        }
        new
    }

    pub fn remove(&mut self, id: &u64) -> bool {
        let was = self.set.remove(id);
        if was {
            self.sum = self.sum.wrapping_sub(id_share(*id));
        }
        was
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&u64) -> bool) {
        let mut sum = self.sum;
        self.set.retain(|id| {
            let k = keep(id);
            if !k {
                sum = sum.wrapping_sub(id_share(*id));
            }
            k
        });
        self.sum = sum;
    }

    /// The sum, summed afresh (what the kept one must equal: tests hold them together).
    pub fn sum_full(&self) -> u64 {
        IdSet::from(self.set.clone()).sum
    }
}

/// The things waiting for room, with what each is, and the wrapping sum of their shares kept as
/// it changes ([`IdSet`]'s reasons). Read as a `BTreeMap`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Waiting {
    map: BTreeMap<u64, Want>,
    sum: u64,
}

impl std::ops::Deref for Waiting {
    type Target = BTreeMap<u64, Want>;
    fn deref(&self) -> &BTreeMap<u64, Want> {
        &self.map
    }
}

impl Waiting {
    pub fn insert(&mut self, id: u64, w: Want) {
        if let Some(old) = self.map.insert(id, w) {
            self.sum = self.sum.wrapping_sub(want_share(id, &old));
        }
        self.sum = self.sum.wrapping_add(want_share(id, &w));
    }

    pub fn remove(&mut self, id: &u64) -> Option<Want> {
        let old = self.map.remove(id);
        if let Some(w) = &old {
            self.sum = self.sum.wrapping_sub(want_share(*id, w));
        }
        old
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.sum = 0;
    }

    /// The sum, summed afresh.
    pub fn sum_full(&self) -> u64 {
        self.map.iter().fold(0u64, |s, (id, w)| s.wrapping_add(want_share(*id, w)))
    }
}

impl Fire {
    /// After a step: every node that burnt out at it, whose material fire destroys or chars,
    /// waits for fire (taken from the state, so none is missed however many burnt out).
    pub(crate) fn note_burnt(&mut self, sim: &Elementa) {
        for id in sim.burnt_now() {
            if burnt_of(sim, id) != Burnt::Kept && self.doomed.len() < MAX_DOOMED {
                self.doomed.insert(id);
            }
        }
    }

    /// What fire takes this tick: lowest id first, each with its fate now (spared and vanished
    /// ones leave the queue too), at most [`MAX_DESTROY_PER_TICK`] things and
    /// [`MAX_TAKEN_PER_TICK`] entities, a deletion counting everything below it. A deletion
    /// larger than what is left of the tick waits for the next, and the things after it too; one
    /// larger than a whole tick goes in parts, a tick's worth at a time, and stays doomed until
    /// it goes itself.
    pub(crate) fn take_doomed(&mut self, sim: &Elementa, ground: &dyn Ground) -> Vec<Taken> {
        let mut out = Vec::new();
        let (mut left, mut looked) = (MAX_TAKEN_PER_TICK, 0usize);
        while let Some(id) = self.doomed.first().copied() {
            if left == 0 || looked == MAX_DESTROY_PER_TICK {
                break;
            }
            looked += 1;
            let (fate, size) = ground.fate_of(burnt_of(sim, id), id);
            match fate {
                Fate::Spared => {
                    self.doomed.remove(&id);
                }
                Fate::Charred => {
                    self.doomed.remove(&id);
                    left -= 1;
                    out.push(Taken { id, fate, count: 1, whole: true });
                }
                Fate::Gone if size <= left => {
                    self.doomed.remove(&id);
                    left -= size;
                    out.push(Taken { id, fate, count: size, whole: true });
                }
                Fate::Gone if left == MAX_TAKEN_PER_TICK => {
                    // Alone and larger than a tick: a tick's worth of what is below it.
                    out.push(Taken { id, fate, count: left, whole: false });
                    left = 0;
                }
                Fate::Gone => break,
            }
        }
        out
    }

    /// What fire deleted (`ids`, with what was below it) leaves the simulation at once, in the
    /// tick that deleted it (one batched remove): so that an undo of the deletion before the next
    /// tick brings it back new to the feed, tracked afresh, as an undo after it does.
    pub(crate) fn forget(&mut self, sim: &mut Elementa, ids: &[u64]) {
        if ids.is_empty() {
            return;
        }
        for id in ids {
            self.waiting.remove(id);
            self.charred.remove(id);
            self.doomed.remove(id);
        }
        sim.remove_many(ids);
    }

    /// A thing fire charred.
    pub(crate) fn note_charred(&mut self, id: u64) {
        if self.charred.len() < MAX_DOOMED {
            self.charred.insert(id);
        }
    }

    /// The new (`adds`, sorted by id) and the waiting together, lowest ids first while there is
    /// `room`: what to add; the rest wait. The run's feed and a prediction's both admit so.
    pub(crate) fn admit(&mut self, room: usize, adds: Vec<(u64, Want)>) -> Vec<NodeDesc> {
        for (id, _) in &adds {
            self.waiting.remove(id);
        }
        // The lowest ids of both, up to the room: what is looked at is the room and the adds,
        // never the whole of what waits.
        let mut take = Vec::new();
        let mut from_wait = Vec::new();
        let mut adds = adds.into_iter().peekable();
        {
            let mut wait = self.waiting.iter().map(|(id, w)| (*id, *w)).peekable();
            while take.len() < room {
                let from_adds = match (adds.peek(), wait.peek()) {
                    (Some((a, _)), Some((b, _))) => a < b,
                    (Some(_), None) => true,
                    (None, Some(_)) => false,
                    (None, None) => break,
                };
                let (id, w) = if from_adds { adds.next() } else { wait.next().inspect(|(id, _)| from_wait.push(*id)) }.expect("peeked");
                take.push(w.desc(id));
            }
        }
        for id in from_wait {
            self.waiting.remove(&id);
        }
        for (id, w) in adds {
            self.waiting.insert(id, w);
        }
        take
    }

    /// The one state hash: the crate's, the acts waiting, the things waiting for room (with what
    /// each is), the doomed and the charred. No walk of anything the world's size sets: the
    /// crate's nodes, the waiting, the doomed and the charred enter as their counts and running
    /// sums ([`IdSet`], [`Waiting`], `specula_elementa::sim::node_hash`), so a tick's hash costs
    /// the same at one tracked thing or a hundred thousand; the acts are at most 64.
    pub fn hash(&self, sim: &Elementa) -> u64 {
        self.hash_with(sim.hash(), self.waiting.sum, self.doomed.sum, self.charred.sum)
    }

    /// [`Fire::hash`] with every sum made afresh (a walk of everything): what the kept sums must
    /// give, whatever path reached the state (tests hold the two together).
    pub fn hash_full(&self, sim: &Elementa) -> u64 {
        self.hash_with(sim.hash_full(), self.waiting.sum_full(), self.doomed.sum_full(), self.charred.sum_full())
    }

    fn hash_with(&self, sim: u64, waiting: u64, doomed: u64, charred: u64) -> u64 {
        let mut h = StableHasher::with_seed(0x656c_6d65_6e74_6163);
        h.write_u64(sim);
        h.write_u64(self.pending.len() as u64);
        for a in &self.pending {
            write_act(&mut h, a);
        }
        h.write_u64(self.waiting.len() as u64);
        h.write_u64(waiting);
        for (len, sum) in [(self.doomed.len(), doomed), (self.charred.len(), charred)] {
            h.write_u64(len as u64);
            h.write_u64(sum);
        }
        // (Nothing is written when no walk is under way, so a world fed whole hashes as before.)
        if let Some(after) = self.walk {
            h.write_u8(0x57);
            h.write_u64(after.map_or(0, |a| a.saturating_add(1)));
        }
        h.finish()
    }
}

/// A prediction's ground and its share of the run's code (`elementa_check`): made on the engine
/// thread from the state the next tick would start from, then run on a worker with the copy.
pub struct Forecast {
    fire: Fire,
    /// Each burnable node's fate as the world stood, and the entities a deletion takes (itself
    /// and all below).
    fates: BTreeMap<u64, (Fate, usize)>,
    /// The tracked things found below each tracked thing, nearest first (what a deletion takes
    /// of the simulation with it).
    children: BTreeMap<u64, Vec<u64>>,
    /// The entities each deletion took (whole, or a tick's part), by the thing deleted: a fate
    /// asked later takes off what was taken below it.
    taken: BTreeMap<u64, usize>,
    /// The steps run, and the things taken over several ticks: (the step of the first part, the
    /// step it went itself), at most [`MAX_SAID_PARTS`].
    steps: u32,
    pub parts: BTreeMap<u64, (u32, Option<u32>)>,
    /// Things fire deleted in the prediction (with what was below them).
    gone: BTreeSet<u64>,
    /// Ids fire deleted at the last tick, whose nodes the next tick's feed takes away.
    removes: Vec<u64>,
    limit: usize,
    /// Why the answer may differ from a run, if it may.
    pub inexact: Option<&'static str>,
    /// The state hash after the last tick run ([`Fire::hash`]).
    pub hash: u64,
    /// The state hash after each tick run, in order (at most [`specula_elementa::MAX_CHECK_TICKS`]).
    pub hashes: Vec<u64>,
}

/// Things taken over several ticks a prediction names, at most.
pub const MAX_SAID_PARTS: usize = 16;

struct Frozen<'a> {
    fates: &'a BTreeMap<u64, (Fate, usize)>,
    children: &'a BTreeMap<u64, Vec<u64>>,
    gone: &'a BTreeSet<u64>,
    taken: &'a BTreeMap<u64, usize>,
}

/// The tracked things a deletion of `id` takes with it (itself and those found below it), by id.
fn tracked_below(children: &BTreeMap<u64, Vec<u64>>, id: u64) -> Vec<u64> {
    let mut out = vec![id];
    let mut at = 0;
    while at < out.len() {
        if let Some(c) = children.get(&out[at]) {
            out.extend(c.iter().copied());
        }
        at += 1;
    }
    out.sort_unstable();
    out
}

impl Ground for Frozen<'_> {
    fn fate_of(&self, _: Burnt, id: u64) -> (Fate, usize) {
        if self.gone.contains(&id) {
            return (Fate::Spared, 1);
        }
        match self.fates.get(&id) {
            None => (Fate::Spared, 1),
            Some((f, size)) => {
                // What deletions below it (and its own parts) took is no longer there.
                let took: usize = tracked_below(self.children, id).iter().map(|b| self.taken.get(b).copied().unwrap_or(0)).sum();
                (*f, size.saturating_sub(took).max(1))
            }
        }
    }
}

impl Forecast {
    /// After each step, as the engine does after a run's: what burnt out waits, fire takes its
    /// tick's share (lowest id first), and what it deletes is gone from the next tick's feed.
    pub fn after(&mut self, sim: &mut Elementa) {
        self.steps += 1;
        self.fire.note_burnt(sim);
        let taken = self.fire.take_doomed(sim, &Frozen { fates: &self.fates, children: &self.children, gone: &self.gone, taken: &self.taken });
        for t in taken {
            match t.fate {
                Fate::Gone => {
                    *self.taken.entry(t.id).or_insert(0) += t.count;
                    let below = tracked_below(&self.children, t.id);
                    if !t.whole || self.parts.contains_key(&t.id) {
                        if self.parts.len() < MAX_SAID_PARTS || self.parts.contains_key(&t.id) {
                            let step = self.steps;
                            let e = self.parts.entry(t.id).or_insert((step, None));
                            if t.whole {
                                e.1 = Some(step);
                            }
                        }
                        if !t.whole && below.len() > 1 {
                            self.inexact = Some("a thing with more below it than a tick takes goes over several ticks, and the prediction does not know which of the tracked things below it each tick takes (it takes them when the thing itself goes)");
                        }
                    }
                    if t.whole {
                        self.removes.extend(below.iter().copied());
                        self.gone.extend(below);
                    }
                }
                _ => self.fire.note_charred(t.id),
            }
        }
        // What fire deleted leaves the simulation now, as in a run ([`Fire::forget`]).
        let removes = std::mem::take(&mut self.removes);
        self.fire.forget(sim, &removes);
        self.hash = self.fire.hash(sim);
        self.hashes.push(self.hash);
    }

    /// Before each step after the first, as a run's feed: the things waiting come in, lowest
    /// first, as the room fire made comes.
    pub fn before(&mut self, sim: &mut Elementa) {
        if !self.fire.waiting.is_empty() {
            let room = self.limit.saturating_sub(sim.nodes().len());
            let take = self.fire.admit(room, Vec::new());
            if !take.is_empty() {
                let _ = sim.add_many(&take);
            }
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
/// Things not tracked because their `element` is wrong: messages kept by id at most (every id is
/// kept, the messages past these are not).
pub const MAX_PROBLEMS: usize = 256;
/// Acts waiting for the next tick, at most (the crate's own ceiling a tick): more are dropped
/// and counted.
pub const MAX_PENDING_ACTS: usize = specula_elementa::sim::MAX_ACTS_PER_TICK as usize;
/// The engine's framing of the save section; the crate's section is inside it. Version 2
/// (2026-11-25) keeps the things waiting for room, the charred, and what the next feed has to
/// read; version 3 a walk's place; version 4 (2026-11-28) whether a simulation runs, so that a
/// walk under way before anything is tracked is saved too. Versions 1 to 3 still load (a
/// version 1 section's list of destroyed ids is no longer used).
pub const SECTION_VERSION: u32 = 4;
/// Events Elementa tells the rules in one tick, at most, a `more` event with the counts past
/// them included (so at most 63 named when there are more).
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
    pub(crate) fn act(&self) -> Act {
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
}

fn problem(code: &'static str, message: impl Into<String>) -> Json {
    Json::obj([("error", Json::from(code)), ("message", Json::from(message.into()))])
}

/// The keys an `element` object may have.
const KEYS: [&str; 6] = ["material", "fuel_s", "heat", "wet", "size", "fireproof"];

/// Whether and as what entity `e` is tracked under `config`: `Ok(None)` when it is not, an
/// error (a structured problem) when its `element` is wrong. The tags fire and the project put
/// on (`charred`, `fireproof`) are never looked up, so that charring a thing never changes what
/// it is.
pub fn member(config: &Config, e: &Entity) -> Result<Option<Want>, Json> {
    if e.transient {
        return Ok(None);
    }
    let by_tag = || e.tags.iter().filter(|t| *t != CHARRED_TAG && *t != FIREPROOF_TAG).find_map(|t| config.tag(t));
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

/// An entity's box in the world (centre, half size), before the offset, from world data alone:
/// its world bounds, a model's unit box under its transform (a model's built bounds come from a
/// worker, so they are never read), a point for a text (its laid ink depends on the fonts this
/// machine has) and for a thing with no geometry, or `size` centred on its position.
pub fn entity_box(e: &Entity, size: Option<Vec3>) -> (Vec3, Vec3) {
    if let Some(s) = size {
        return (e.world_position(), s * 0.5);
    }
    let local = match e.shape {
        Shape::Model => Some((Vec3::new(-0.5, -0.5, -0.5), Vec3::new(0.5, 0.5, 0.5))),
        Shape::Text => None,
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

/// What one feed changes beside the simulation: problems found and cleared, by id.
#[derive(Default)]
struct FeedOut {
    problems: Vec<(u64, Json)>,
    cleared: Vec<u64>,
    added_waiting: bool,
}

/// What the next feed has to read: every entity, or these ids (and the world's record since).
#[derive(Clone, Debug, PartialEq)]
enum Dirty {
    All,
    Ids(Vec<u64>),
    /// A walk of every entity under way, past this id (`None`: none read yet), and these ids
    /// changed besides (section version 3).
    Walk(Option<u64>, Vec<u64>),
}

/// Elementa's place in the engine: the simulation, and what feeds and reads it.
#[derive(Default)]
pub struct Host {
    /// `None` until anything is tracked or a project names its elements.
    sim: Option<Box<Elementa>>,
    /// What decides a run besides the crate's state ([`Fire`]).
    fire: Fire,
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
    /// Ids a load says the next feed must read besides what changed after it.
    dirty: Vec<u64>,
    /// Every thing not tracked because its `element` is wrong, by id; why, for the first
    /// [`MAX_PROBLEMS`].
    problem_ids: BTreeSet<u64>,
    problems: BTreeMap<u64, Json>,
    /// Recent tick hashes, `(tick, hash)` ([`Fire::hash`], after fire's destruction).
    pub hashes: VecDeque<(u64, u64)>,
    /// The last step's report and the engine tick it ran at.
    last: Option<(u64, StepReport)>,
    /// Reused for each step's events.
    events: Events,
    biting: Biting,
    /// As of the last grid update: crowded cells and the most in a cell, and what moving 1% of
    /// the nodes into other cells costs (counted), so that `elementa_info` reads them for free.
    crowded: (u32, u32),
    moving_1pc: u64,
    /// Counters for `elementa_info` (not hashed: they say what was done, never decide it).
    acts_applied: u64,
    acts_failed: u64,
    acts_dropped: u64,
    told: u64,
    untold: u64,
    unheard: u64,
    restarts: u64,
    full_feeds: u64,
    /// Wall-clock milliseconds of recent ticks (this machine's figure, for `elementa_info`).
    step_ms: VecDeque<f64>,
    /// The simulation is lent to the modules' calls (read by `Cx::element`).
    lent: bool,
    /// Destroyed, charred, and refused by the reserved-data rules, all told.
    pub destroyed_count: u64,
    pub charred_count: u64,
    /// Entities fire deleted as parts of a thing larger than a tick takes, all told.
    pub parts_taken: u64,
    pub destroy_refused: u64,
    /// Predictions in flight (`elementa_check`): kept across a reset, each answers about the
    /// state it was asked from.
    #[cfg(feature = "agent")]
    pub checks: crate::elementa_tools::Checks,
    /// [`Host::config`] shared with the write policy's fire rule (`None`: to be made again, after
    /// the file was read, a load or a reset).
    shared: Option<std::sync::Arc<Config>>,
}

/// What a save's `elementa` section holds, parsed (on a worker) and checked.
pub struct Restored {
    /// `None`: nothing ran yet, but a walk of the world was under way (version 4).
    pub sim: Option<Box<Elementa>>,
    fire: Fire,
    dirty: Dirty,
    problem_ids: BTreeSet<u64>,
}

fn decode(e: DecodeError) -> crate::savegame::SaveError {
    crate::savegame::SaveError::new("bad_save", format!("the save's elementa section is damaged: {e}")).in_section("elementa").at(e.offset).with("field", e.field.as_str())
}

fn bad(m: String) -> crate::savegame::SaveError {
    crate::savegame::SaveError::new("bad_save", format!("the save's elementa section: {m}")).in_section("elementa")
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

/// Rising ids, at most `most`.
fn read_ids(r: &mut ByteReader<'_>, field: &'static str, most: usize) -> Result<BTreeSet<u64>, crate::savegame::SaveError> {
    let n = r.count(field, most, 8).map_err(decode)?;
    let (mut out, mut last) = (BTreeSet::new(), None);
    for _ in 0..n {
        let id = r.u64(field).map_err(decode)?;
        if last.is_some_and(|l| l >= id) {
            return Err(bad(format!("the {field} ids must rise")));
        }
        last = Some(id);
        out.insert(id);
    }
    Ok(out)
}

fn write_ids<'a>(w: &mut ByteWriter, ids: impl ExactSizeIterator<Item = &'a u64>) {
    w.len_u32(ids.len());
    for id in ids {
        w.u64(*id);
    }
}

/// Ids a save may list for the next feed, at most (every persistent entity, at worst).
const MAX_DIRTY: usize = 1 << 24;

impl Host {
    /// Forgets everything (a new world).
    pub fn reset(&mut self) {
        #[cfg(feature = "agent")]
        let checks = std::mem::take(&mut self.checks);
        *self = Host::default();
        #[cfg(feature = "agent")]
        {
            self.checks = checks;
        }
    }

    /// Whether anything runs.
    pub fn is_active(&self) -> bool {
        self.sim.is_some()
    }

    /// The simulation (`None` while nothing runs, or while it is lent to the modules).
    pub fn sim(&self) -> Option<&Elementa> {
        self.sim.as_deref()
    }

    /// Tracked things waiting for room under the node limit, with what each is.
    pub fn waiting(&self) -> &BTreeMap<u64, Want> {
        &self.fire.waiting.map
    }

    /// Things not tracked because their `element` is wrong (why, for the first 256).
    pub fn problems(&self) -> &BTreeMap<u64, Json> {
        &self.problems
    }

    /// The acts waiting for the next tick.
    pub fn pending(&self) -> &[Asked] {
        &self.fire.pending
    }

    /// The burnt-out things waiting for fire, and the things it charred.
    pub fn doomed(&self) -> &BTreeSet<u64> {
        &self.fire.doomed.set
    }

    pub fn charred(&self) -> &BTreeSet<u64> {
        &self.fire.charred.set
    }

    /// The last step's report and the tick it ran at.
    pub fn last(&self) -> Option<&(u64, StepReport)> {
        self.last.as_ref()
    }

    /// The one state hash ([`Fire::hash`]; `None` while nothing runs).
    pub fn hash(&self) -> Option<u64> {
        self.sim.as_ref().map(|s| self.fire.hash(s))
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
            if self.fire.pending.len() >= MAX_PENDING_ACTS {
                self.acts_dropped += 1;
                specula_core::trace_event!(&ELEMENTA, Warn, "elementa.act_dropped", kind = a.kind.name(), waiting = self.fire.pending.len() as u64, why = "64 acts already wait for the next tick");
            } else {
                self.fire.pending.push(a);
            }
        }
    }

    /// [`Host::config`], shared (made again only when it may have changed).
    pub fn shared_config(&mut self) -> std::sync::Arc<Config> {
        if self.shared.is_none() {
            self.shared = Some(std::sync::Arc::new(self.config()));
        }
        std::sync::Arc::clone(self.shared.as_ref().expect("made above"))
    }

    /// The config that runs now (the simulation's, else the one a new one would start with).
    pub fn config(&self) -> Config {
        match (&self.sim, &self.base) {
            (Some(s), _) => s.config().clone(),
            (None, Some(c)) => c.clone(),
            (None, None) => Config::default(),
        }
    }

    /// The start's release (docs/design/WORKERS.md, "The start mount lands before tick 1",
    /// section 2, step 3): the start's files are in the store, and Elementa follows the
    /// project's `elements.json` once, at the game's `hz`, before any call is let in and before
    /// tick 1 (whose own `follow_file` then finds the file already seen).
    pub(crate) fn follow_now(&mut self, world: &World, hz: u32) {
        self.follow_file(world, hz);
    }

    /// Reads the project's `elements.json` from the store when it changed. A new config starts
    /// the simulation again (from the world, at this tick).
    fn follow_file(&mut self, world: &World, hz: u32) {
        let hash = world.files().get(FILE).map(|f| f.hash);
        if self.file_seen && hash == self.file {
            return;
        }
        let now = world.files().get(FILE).map(|f| (f.hash, std::sync::Arc::clone(&f.text)));
        self.shared = None;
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
                        self.fire = Fire::default();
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
        self.problem_ids.insert(id);
        if self.problems.len() < MAX_PROBLEMS || self.problems.contains_key(&id) {
            self.problems.insert(id, p);
        }
    }

    fn clear_problem(&mut self, id: u64) {
        self.problem_ids.remove(&id);
        self.problems.remove(&id);
    }

    /// The ids every thing this host knows of is kept under: nodes, the waiting, problems, the
    /// doomed and the charred.
    fn known_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.sim.iter().flat_map(|s| s.nodes().iter().map(|n| n.id)).chain(self.fire.waiting.keys().copied()).chain(self.problem_ids.iter().copied()).chain(self.fire.charred.iter().copied())
    }

    /// What the next feed reads: the ids that changed since the last feed (sorted; the world's
    /// change record, or past it the entities' stamps and the known ids now gone, with what a
    /// load said to read), or `None`: every entity (the first feed, a restart, a wholesale
    /// replacement). Never changes anything.
    fn changed(&self, world: &World, generation: u64) -> Option<Vec<u64>> {
        let (g, e) = self.synced?;
        if g != generation {
            return None;
        }
        let mut ids: Vec<u64> = match world.draw_changes_since(e) {
            Some(it) => it.collect(),
            None if world.draw_stamps_reach(e) => {
                // More changes than the record holds: the stamps say which entities changed
                // (one cheap read each, no entity's data), and what is gone is found among the
                // ids this host keeps.
                let mut v: Vec<u64> = world.persistent_entities().filter(|x| x.draw_stamp() > e).map(|x| x.id).collect();
                v.extend(self.known_ids().filter(|id| world.get(*id).is_none()));
                v
            }
            None => return None,
        };
        ids.extend(self.dirty.iter().copied());
        ids.sort_unstable();
        ids.dedup();
        Some(ids)
    }

    /// Syncs Elementa with what changed in the world since the last sync, and with the next
    /// slice of a walk of every entity while one is under way (one starts when the change record
    /// cannot say what changed: the first feed, a restart, a wholesale replacement).
    fn sync(&mut self, world: &World, generation: u64, hz: u32) -> bool {
        let epoch = world.draw_epoch();
        let changed = self.changed(world, generation);
        let walk = if changed.is_none() { Some(None) } else { self.fire.walk };
        let room_now = self.sim.as_ref().map_or(1, |s| (s.config().limits.nodes as usize).saturating_sub(s.nodes().len()));
        if walk.is_none() && changed.as_ref().is_some_and(Vec::is_empty) && (self.fire.waiting.is_empty() || room_now == 0) {
            // Nothing changed, and nothing waiting can come in: nothing to do (no walk at all).
            self.synced = Some((generation, epoch));
            return false;
        }
        let mut ids = match changed {
            Some(ids) => ids,
            None => {
                // A walk of every entity starts (what the result depends on is the world and the
                // nodes, never which of the ways ran).
                self.full_feeds += 1;
                self.fire.waiting.clear();
                self.problem_ids.clear();
                self.problems.clear();
                Vec::new()
            }
        };
        // The walk's slice: the next entities by id. What changed past the walk's place is read
        // when the walk gets there, as it is then.
        let (mut range, mut next_walk) = (None, None);
        if let Some(after) = walk {
            ids.retain(|id| after.is_some_and(|a| *id <= a));
            let slice: Vec<u64> = world.persistent_entities_between(after, u64::MAX).take(WALK_PER_TICK).map(|e| e.id).collect();
            let upto = match slice.last() {
                Some(last) if slice.len() == WALK_PER_TICK => {
                    next_walk = Some(Some(*last));
                    *last
                }
                _ => u64::MAX,
            };
            range = Some((after, upto));
            ids.extend(slice);
        }
        self.dirty.clear();
        let config = self.config();
        let (removes, moves, adds, out) = Self::plan(self.sim.as_deref(), &mut self.fire, &config, world, &ids, range);
        for id in out.cleared {
            self.clear_problem(id);
        }
        for (id, p) in out.problems {
            self.note_problem(id, p);
        }
        if !adds.is_empty() && !self.ensure_sim(hz) {
            return false;
        }
        self.synced = Some((generation, epoch));
        self.fire.walk = next_walk;
        let was_waiting = !self.fire.waiting.is_empty() || out.added_waiting;
        let Some(sim) = self.sim.as_mut() else { return false };
        let fed = !removes.is_empty() || !adds.is_empty() || !moves.is_empty();
        let refused = Self::apply(sim, &mut self.fire, &removes, &moves, adds);
        let limit = sim.config().limits.nodes;
        for (id, p) in refused {
            self.note_problem(id, p);
        }
        if !self.fire.waiting.is_empty() && !was_waiting {
            specula_core::trace_event!(&ELEMENTA, Warn, "elementa.node_limit", waiting = self.fire.waiting.len() as u64, limit = u64::from(limit), why = "more things are tracked than limits.nodes: the lowest ids are in, the rest wait for room");
        }
        self.biting.nodes = !self.fire.waiting.is_empty();
        fed
    }

    /// The walk of every entity under way, if any: `Some(after)`, the last id it read (`None`:
    /// none yet); also when the next feed would start one.
    pub fn walking(&self, world: &World, generation: u64) -> Option<Option<u64>> {
        match self.fire.walk {
            Some(w) => Some(w),
            None if self.sim.is_some() && self.changed(world, generation).is_none() => Some(None),
            None => None,
        }
    }

    /// What a feed of `ids` (sorted) does: the removes (by id), the moves (by id) and the adds
    /// (by id), and the problems found. `range` `(after, upto)`: `ids` holds every entity with an
    /// id past `after` up to `upto` (a walk's slice), so what else is kept in it is gone.
    #[allow(clippy::type_complexity)]
    fn plan(sim: Option<&Elementa>, fire: &mut Fire, config: &Config, world: &World, ids: &[u64], range: Option<(Option<u64>, u64)>) -> (Vec<u64>, Vec<(u64, Want)>, Vec<(u64, Want)>, FeedOut) {
        let mut out = FeedOut::default();
        let mut removes: Vec<u64> = Vec::new();
        let mut moves: Vec<(u64, Want)> = Vec::new();
        let mut adds: Vec<(u64, Want)> = Vec::new();
        for &id in ids {
            let e = world.get(id);
            let want = e.map(|e| member(config, e));
            let node = sim.and_then(|s| s.node(id)).map(|n| (n.material, bits(n.center), bits(n.half)));
            // A charred thing whose `charred` tag was taken away (its char undone) is tracked
            // afresh, as a deleted one brought back is.
            let unchar = fire.charred.contains(&id) && !e.is_some_and(|e| e.tags.contains(CHARRED_TAG));
            if unchar || !matches!(want, Some(Ok(Some(_)))) {
                fire.charred.remove(&id);
            }
            match want {
                None | Some(Ok(None)) => {
                    out.cleared.push(id);
                    fire.waiting.remove(&id);
                    fire.doomed.remove(&id);
                    if node.is_some() {
                        removes.push(id);
                    }
                }
                Some(Err(p)) => {
                    fire.waiting.remove(&id);
                    fire.doomed.remove(&id);
                    out.problems.push((id, p));
                    if node.is_some() {
                        removes.push(id);
                    }
                }
                Some(Ok(Some(w))) => {
                    out.cleared.push(id);
                    match node {
                        Some((m, c, h)) if m == w.material && !unchar => {
                            if c != bits(w.center) || h != bits(w.half) {
                                moves.push((id, w));
                            }
                        }
                        Some(_) => {
                            fire.doomed.remove(&id);
                            removes.push(id);
                            adds.push((id, w));
                        }
                        None => {
                            out.added_waiting |= fire.waiting.contains_key(&id);
                            adds.push((id, w));
                        }
                    }
                }
            }
        }
        if let Some((after, upto)) = range {
            // Within the slice, what is kept of an entity that is not there now is let go.
            let gone = |id: u64| after.is_none_or(|a| id > a) && id <= upto && ids.binary_search(&id).is_err();
            // Only the slice's own ids are looked at (the nodes by id, the sets by range), never
            // everything kept.
            if let Some(s) = sim {
                let nodes = s.nodes();
                let from = after.map_or(0, |a| nodes.partition_point(|n| n.id <= a));
                let to = nodes.partition_point(|n| n.id <= upto);
                removes.extend(nodes[from..to.max(from)].iter().map(|n| n.id).filter(|id| gone(*id)));
            }
            // (A range may not start past its end: the slice is past `after` whenever it has one.)
            let lo = after.map_or(std::ops::Bound::Unbounded, |a| std::ops::Bound::Excluded(a.min(upto)));
            let span = (lo, std::ops::Bound::Included(upto));
            let lost: Vec<u64> = fire.charred.range(span).copied().filter(|id| gone(*id)).collect();
            for id in &lost {
                fire.charred.remove(id);
            }
            let lost: Vec<u64> = fire.doomed.range(span).copied().filter(|id| gone(*id)).collect();
            for id in &lost {
                fire.doomed.remove(id);
            }
            removes.sort_unstable();
            removes.dedup();
        }
        (removes, moves, adds, out)
    }

    /// Feeds the simulation in the one fixed order: the removes in one batch, the moves by id
    /// (a move the crate refuses takes the thing out, with why), then the new and the waiting
    /// together in one `add_many`, lowest ids first while there is room ([`Fire::admit`]).
    /// Returns what the crate refused, by id.
    fn apply(sim: &mut Elementa, fire: &mut Fire, removes: &[u64], moves: &[(u64, Want)], adds: Vec<(u64, Want)>) -> Vec<(u64, Json)> {
        let mut refused = Vec::new();
        if !removes.is_empty() {
            sim.remove_many(removes);
        }
        let mut out_too = Vec::new();
        for (id, w) in moves {
            if let Err(e) = sim.move_node(*id, w.center, w.half) {
                out_too.push(*id);
                refused.push((*id, e.to_json()));
            }
        }
        if !out_too.is_empty() {
            sim.remove_many(&out_too);
        }
        let room = (sim.config().limits.nodes as usize).saturating_sub(sim.nodes().len());
        let take = fire.admit(room, adds);
        if !take.is_empty() && sim.add_many(&take).is_err() {
            // (Never expected: every box was checked first. One at a time, so that one wrong
            // thing leaves the rest tracked.)
            for d in take {
                let id = d.id;
                if let Err(e) = sim.add(d) {
                    refused.push((id, e.to_json()));
                }
            }
        }
        refused
    }

    /// One tick (after physics): the file, the change feed, the wind, the acts asked for, the
    /// step, and what burnt out joins fire's queue. Returns the step's events to tell the rules
    /// (at the next tick), in the step's order; the engine destroys and records the hash next.
    pub fn tick(&mut self, world: &World, generation: u64, hz: u32, tick: u64) -> bool {
        if self.lent {
            // (Never: the modules' calls give it back before the tick goes on.)
            return false;
        }
        self.follow_file(world, hz);
        if self.sim.is_none() && (self.file.is_some() || !self.fire.pending.is_empty()) {
            self.ensure_sim(hz);
        }
        self.sync(world, generation, hz);
        let Some(sim) = self.sim.as_mut() else {
            // Nothing runs: acts reach nothing.
            self.acts_dropped += self.fire.pending.len() as u64;
            self.fire.pending.clear();
            return false;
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
        for a in std::mem::take(&mut self.fire.pending) {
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
        // Every node that burnt out of a material fire destroys or chars waits for it (its fate
        // decided when it is taken: a thing marked fireproof by then is spared).
        self.fire.note_burnt(sim);
        if r.grid_updated {
            self.crowded = sim.crowded_cells();
            let n = sim.nodes().len() as u64;
            self.moving_1pc = sim.moving_grid_ops(n.div_ceil(100) * u64::from(sim.ticks_per_step()));
        }
        let limits = sim.config().limits;
        self.last = Some((tick, r));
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
        if r.grid_updated && self.crowded.0 != self.biting.crowded {
            if self.crowded.0 > 0 {
                specula_core::trace_event!(&ELEMENTA, Warn, "elementa.crowded_cells", cells = u64::from(self.crowded.0), most_in_a_cell = u64::from(self.crowded.1), why = "no ember can land in a cell holding more things than the work limit can look at: a smaller cell_m or a larger limits.work");
            }
            self.biting.crowded = self.crowded.0;
        }
        true
    }

    /// The engine thread's time for one tick of Elementa (everything it cost: the feed, the
    /// step, fire's destruction, the hash, what the rules are told), this machine's figure.
    pub fn note_ms(&mut self, ms: f64) {
        if self.step_ms.len() == TIMES {
            self.step_ms.pop_front();
        }
        self.step_ms.push_back(ms);
    }

    /// Records the tick's hash ([`Fire::hash`], after fire's destruction: what `world_hash`, a
    /// save and a prediction give).
    pub fn record_hash(&mut self, tick: u64) {
        if let Some(h) = self.hash() {
            if self.hashes.len() == HASHES {
                self.hashes.pop_front();
            }
            self.hashes.push_back((tick, h));
        }
    }

    /// The step's events and fire's `destroyed` as the rules hear them: `element` with `kind`,
    /// at most [`MAX_TOLD`] in all; past that, the first 63 and one `more` with the counts by
    /// kind (including the crate's own overflow).
    fn told_events(&self, world: &World, tick: u64, destroyed: Vec<Value>) -> Vec<(&'static str, Value)> {
        let kind_word = |k: EventKind| k.name().trim_start_matches("element.");
        let unnamed: u64 = self.events.unnamed.iter().map(|n| u64::from(*n)).sum();
        let total = self.events.list.len() + destroyed.len();
        let named = if total > MAX_TOLD || unnamed > 0 { MAX_TOLD - 1 } else { total };
        let mut out = Vec::with_capacity(named + 1);
        let mut more = [0u64; 5];
        let mut more_destroyed = 0u64;
        for ev in &self.events.list {
            if out.len() >= named {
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
                let burnt = self.sim.as_ref().map_or(Burnt::Kept, |s| burnt_of(s, ev.id));
                v = v.with("then", fate(world, burnt, ev.id).name());
            }
            out.push(("element", v));
        }
        for d in destroyed {
            if out.len() >= named {
                more_destroyed += 1;
            } else {
                out.push(("element", d));
            }
        }
        for (k, n) in self.events.unnamed.iter().enumerate() {
            more[k] += u64::from(*n);
        }
        if more.iter().any(|n| *n > 0) || more_destroyed > 0 {
            let mut counts = Value::map();
            for k in specula_elementa::sim::EVENT_KINDS {
                if more[k as usize] > 0 {
                    counts = counts.with(kind_word(k), more[k as usize]);
                }
            }
            if more_destroyed > 0 {
                counts = counts.with("destroyed", more_destroyed);
            }
            out.push(("element", Value::map().with("kind", "more").with("counts", counts).with("tick", tick)));
        }
        debug_assert!(out.len() <= MAX_TOLD);
        out
    }

    /// The burnt-out things to destroy or char this tick ([`Fire::take_doomed`] on the world).
    pub fn take_doomed(&mut self, world: &World) -> Vec<Taken> {
        let Some(sim) = self.sim.as_ref() else { return Vec::new() };
        self.fire.take_doomed(sim, world)
    }

    /// A prediction's start: a copy of the state as the next tick's feed leaves it, and the
    /// reading of its burnable things' fates ([`FateReader`], read on in steps); `None` while
    /// nothing runs. The copy's work is bounded by the node limit and the waiting.
    pub fn forecast_start(&self, world: &World, generation: u64) -> Option<(Box<Elementa>, Fire, FateReader)> {
        let src = self.sim.as_ref()?;
        let mut sim = Box::new((**src).clone());
        let mut fire = self.fire.clone();
        fire.pending.clear();
        // The next tick's feed, on the copies (what changed since the last tick: nothing, or a
        // destruction's removes and the room it made).
        if let Some(ids) = self.changed(world, generation).filter(|ids| !ids.is_empty() || !fire.waiting.is_empty()) {
            let config = sim.config().clone();
            let (removes, moves, adds, _) = Self::plan(Some(&*sim), &mut fire, &config, world, &ids, None);
            Self::apply(&mut sim, &mut fire, &removes, &moves, adds);
        }
        // Every burnable thing's fate is read, the waiting's too (they may come in as fire
        // makes room).
        let materials = &sim.config().materials;
        let burnt = |m: u16| materials.get(usize::from(m)).map_or(Burnt::Kept, |m| m.burnt);
        let mut todo: Vec<(u64, Burnt)> = sim.nodes().iter().map(|n| (n.id, burnt(n.material))).chain(fire.waiting.iter().map(|(id, w)| (*id, burnt(w.material)))).filter(|(_, b)| *b != Burnt::Kept).collect();
        todo.sort_unstable_by_key(|(id, _)| *id);
        let mut tracked: Vec<u64> = sim.nodes().iter().map(|n| n.id).chain(fire.waiting.keys().copied()).collect();
        tracked.sort_unstable();
        Some((sim, fire, FateReader::new(todo, tracked)))
    }

    /// What a prediction's start reads against: the world's generation and draw epoch, the
    /// restarts and the file. A reading over several steps holds only while this stays.
    pub fn forecast_key(&self, world: &World, generation: u64) -> (u64, u64, u64, Option<u64>) {
        (generation, world.draw_epoch(), self.restarts, self.file)
    }

    /// The prediction's ground from a finished reading.
    pub fn forecast_finish(sim: Box<Elementa>, fire: Fire, reader: FateReader) -> (Box<Elementa>, Forecast) {
        let mut fates = BTreeMap::new();
        let mut inexact = None;
        for &(id, burnt) in &reader.todo {
            let fate = match reader.read.get(&id) {
                None => {
                    inexact = Some("the reading of fates reached its ceiling (MAX_FATE_READS entities below burnable things): the burnable things it did not read are taken as charred, and a run may delete some of them");
                    (Fate::Charred, 1)
                }
                Some(b) if !b.present || b.own_fireproof => (Fate::Spared, 1),
                Some(_) if burnt == Burnt::Charred => (Fate::Charred, 1),
                Some(b) if b.count > MAX_WALK => {
                    inexact = inexact.or(Some("a burnable thing has more than 4,096 things below it: fire chars it instead of deleting it, and if fire deletes enough of those below in the prediction a run may delete it instead"));
                    (Fate::Charred, 1)
                }
                Some(b) if b.fireproof => (Fate::Charred, 1),
                Some(b) => (Fate::Gone, b.count + 1),
            };
            fates.insert(id, fate);
        }
        let mut children: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for (c, p) in &reader.parent {
            children.entry(*p).or_default().push(*c);
        }
        let limit = sim.config().limits.nodes as usize;
        let hash = fire.hash(&sim);
        (sim, Forecast { fire, fates, children, taken: BTreeMap::new(), steps: 0, parts: BTreeMap::new(), gone: BTreeSet::new(), removes: Vec::new(), limit, inexact, hash, hashes: Vec::new() })
    }

    /// A prediction's start read whole at once (tests; the tool reads it in steps).
    pub fn forecast(&self, world: &World, generation: u64) -> Option<(Box<Elementa>, Forecast)> {
        let (sim, fire, mut reader) = self.forecast_start(world, generation)?;
        reader.read(world, usize::MAX);
        Some(Self::forecast_finish(sim, fire, reader))
    }

    /// Counts what was told, what found no room, and what no module was there to hear.
    pub fn note_told(&mut self, told: u64, untold: u64, unheard: u64) {
        self.told += told;
        self.untold += untold;
        self.unheard += unheard;
    }

    /// Whether a new `elements.json` (`text`), written by `w`, would let fire newly take or alter
    /// a thing under another agent's live claim ([`fire_newly_reaches`]): refused (`claimed`,
    /// naming the first such thing's claim and how many things), else `Ok`. The whole check at
    /// once ([`ClaimsCheck`] in steps is what a write runs, off the engine thread's budget).
    #[cfg(feature = "agent")]
    pub fn check_file_claims(&self, world: &World, claims: &crate::claims::Claims, w: crate::journal::Writer, now: std::time::Instant, text: &str) -> Result<(), WorldError> {
        let generation = self.synced.map_or(0, |(g, _)| g);
        let Some(mut check) = ClaimsCheck::start(self, world, generation, claims, w, now, Some(text)) else { return Ok(()) };
        while !check.read(self, world, usize::MAX) {}
        check.verdict(world, claims, now)
    }

    /// What a claims check reads against: the world's generation, the claims, the file Elementa
    /// runs and its restarts. A check over several steps starts again when this moves (what
    /// changes within one world is re-read by the entities' changes instead).
    #[cfg(feature = "agent")]
    pub fn claims_key(&self, generation: u64, claims: &crate::claims::Claims) -> (u64, u64, Option<u64>, u64) {
        (generation, claims.fingerprint(), self.file, self.restarts)
    }

    /// The section a save keeps (`None` while nothing runs and no walk of the world is under
    /// way), with what the next feed has to read (so that a load goes on as the saving run would,
    /// without reading every entity, and a walk goes on from its place).
    pub fn save_section(&self, world: &World, generation: u64) -> Option<Vec<u8>> {
        if self.sim.is_none() && self.fire.walk.is_none() {
            return None;
        }
        let inner = self.sim.as_ref().map(|s| s.save()).unwrap_or_default();
        let mut w = ByteWriter::with_capacity(inner.len() + 64 + self.fire.pending.len() * 32 + self.fire.waiting.len() * 48 + self.problem_ids.len() * 8);
        w.u32(SECTION_VERSION);
        w.bool(self.sim.is_some());
        if self.sim.is_some() {
            self.write_fire(&mut w, &inner);
        }
        write_ids(&mut w, self.problem_ids.iter());
        self.write_mark(&mut w, world, generation);
        Some(w.into_bytes())
    }

    /// The simulation's part of the section: the crate's state, the acts, the doomed, the
    /// charred and the waiting.
    fn write_fire(&self, w: &mut ByteWriter, inner: &[u8]) {
        w.blob(inner);
        w.len_u32(self.fire.pending.len());
        for a in &self.fire.pending {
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
        write_ids(w, self.fire.doomed.iter());
        write_ids(w, self.fire.charred.iter());
        w.len_u32(self.fire.waiting.len());
        for (id, x) in self.fire.waiting.iter() {
            w.u64(*id);
            w.u16(x.material);
            w.vec3(x.center);
            w.vec3(x.half);
            for v in [x.fuel_s, x.heat, x.wet] {
                w.bool(v.is_some());
                w.f32(v.unwrap_or(0.0));
            }
        }
    }

    /// What the next feed has to read: every entity (0), these ids (1), or a walk's place and
    /// these ids (2).
    fn write_mark(&self, w: &mut ByteWriter, world: &World, generation: u64) {
        match (self.changed(world, generation), self.fire.walk) {
            (None, _) => w.u8(0),
            (Some(ids), None) => {
                w.u8(1);
                write_ids(w, ids.iter());
            }
            (Some(ids), Some(after)) => {
                w.u8(2);
                w.bool(after.is_some());
                w.u64(after.unwrap_or(0));
                write_ids(w, ids.iter());
            }
        }
    }

    /// Reads and checks a save's section (any thread): the crate's own checks of its section,
    /// and each waiting act's. A damaged section is a structured error, never a panic or a hang.
    pub fn parse_section(bytes: &[u8]) -> Result<Restored, crate::savegame::SaveError> {
        let mut r = ByteReader::new(bytes);
        let version = r.u32("version").map_err(decode)?;
        if !(1..=SECTION_VERSION).contains(&version) {
            return Err(crate::savegame::SaveError::new("unsupported_version", format!("the save's elementa section is version {version}; this engine reads 1 to {SECTION_VERSION}"))
                .in_section("elementa")
                .with("version", version));
        }
        let has_sim = version < 4 || r.bool("has_sim").map_err(decode)?;
        let mut fire = Fire::default();
        let mut dirty = Dirty::All;
        let mut problem_ids = BTreeSet::new();
        if !has_sim {
            // A walk under way before anything was tracked: the problems found and its place.
            problem_ids = read_ids(&mut r, "problems", MAX_DIRTY)?;
            dirty = Self::read_mark(&mut r, version)?;
            r.finish().map_err(decode)?;
            return Ok(Restored { sim: None, fire, dirty, problem_ids });
        }
        let inner = r.blob("elementa", crate::savegame::MAX_SECTION_BYTES).map_err(decode)?;
        let sim = Elementa::load(inner).map_err(|e| {
            let mut s = crate::savegame::SaveError::new("bad_save", format!("the save's elementa state doesn't load: {}", e.message)).in_section("elementa");
            s = s.with("cause", e.to_json());
            s
        })?;
        let n = r.count("acts", MAX_PENDING_ACTS, 1 + 1 + 8 + 4).map_err(decode)?;
        for i in 0..n {
            let bad_act = |m: String| bad(format!("act {i}: {m}"));
            let kind = kind_of(r.u8("acts.kind").map_err(decode)?).ok_or_else(|| bad_act("an unknown kind".into()))?;
            let target = match r.u8("acts.target").map_err(decode)? {
                0 => Target::Node(r.u64("acts.id").map_err(decode)?),
                1 => {
                    let at = r.vec3("acts.at").map_err(decode)?;
                    let radius = r.f32("acts.radius").map_err(decode)?;
                    Target::Sphere { at, radius }
                }
                t => return Err(bad_act(format!("an unknown target {t}"))),
            };
            let amount = r.f32("acts.amount").map_err(decode)?;
            fire.pending.push(Asked::check(kind, target, amount).map_err(bad_act)?);
        }
        fire.doomed = read_ids(&mut r, "doomed", MAX_DOOMED)?.into();
        if version == 1 {
            // Version 1 kept the ids fire destroyed (so that one brought back came back burnt
            // out); a thing brought back now comes back whole, so they are read and let go.
            read_ids(&mut r, "destroyed", 16_384)?;
        } else {
            fire.charred = read_ids(&mut r, "charred", MAX_DOOMED)?.into();
            let n = r.count("waiting", MAX_DIRTY, 8 + 2 + 24 + 15).map_err(decode)?;
            let mut last = None;
            let materials = sim.config().materials.len();
            for _ in 0..n {
                let id = r.u64("waiting.id").map_err(decode)?;
                if last.is_some_and(|l| l >= id) {
                    return Err(bad("the waiting ids must rise".into()));
                }
                last = Some(id);
                let material = r.u16("waiting.material").map_err(decode)?;
                let center = r.vec3("waiting.center").map_err(decode)?;
                let half = r.vec3("waiting.half").map_err(decode)?;
                let mut v = [None; 3];
                for x in &mut v {
                    let some = r.bool("waiting.value").map_err(decode)?;
                    let f = r.f32("waiting.value").map_err(decode)?;
                    *x = some.then_some(f);
                }
                let [fuel_s, heat, wet] = v;
                let want = Want { material, center, half, fuel_s, heat, wet };
                if usize::from(material) >= materials || check_box(sim.config(), center, half).is_err() || sim.node(id).is_some() {
                    return Err(bad(format!("waiting thing {id} is not one the config takes, or is tracked already")));
                }
                fire.waiting.insert(id, want);
            }
            problem_ids = read_ids(&mut r, "problems", MAX_DIRTY)?;
            dirty = Self::read_mark(&mut r, version)?;
        }
        r.finish().map_err(decode)?;
        Ok(Restored { sim: Some(Box::new(sim)), fire, dirty, problem_ids })
    }

    /// What the next feed has to read, as [`Host::write_mark`] wrote it.
    fn read_mark(r: &mut ByteReader<'_>, version: u32) -> Result<Dirty, crate::savegame::SaveError> {
        Ok(match r.u8("dirty").map_err(decode)? {
            0 => Dirty::All,
            1 => Dirty::Ids(read_ids(r, "dirty", MAX_DIRTY)?.into_iter().collect()),
            2 if version >= 3 => {
                let some = r.bool("walk").map_err(decode)?;
                let after = r.u64("walk.after").map_err(decode)?;
                Dirty::Walk(some.then_some(after), read_ids(r, "dirty", MAX_DIRTY)?.into_iter().collect())
            }
            k => return Err(bad(format!("an unknown feed mark {k}"))),
        })
    }

    /// Puts a save's state in place (after the world was replaced: the reset has run, and
    /// `generation` is the new world's). The next feed reads what the saving run's would have
    /// (every entity for a version 1 section). The project's file is followed from here on as it
    /// is now: the save's own config runs until the file changes. Returns a note when the two
    /// differ.
    pub fn restore(&mut self, r: Option<Restored>, world: &World, generation: u64) -> Option<Json> {
        self.reset();
        // (A save from before Elementa, or of a world where nothing ran: it starts from the
        // world at the first tick, as the saving run would have.)
        let r = r?;
        let Some(sim) = &r.sim else {
            // A walk under way before anything was tracked (no file then, or one that did not
            // run): its place and the problems it found; the file is read at the next tick, as
            // the saving run had read it at its first.
            for id in r.problem_ids.iter().take(MAX_PROBLEMS) {
                if let Some(Err(p)) = world.get(*id).map(|e| member(&Config::default(), e)) {
                    self.problems.insert(*id, p);
                }
            }
            self.problem_ids = r.problem_ids;
            match r.dirty {
                Dirty::All => {}
                Dirty::Ids(ids) => {
                    self.synced = Some((generation, world.draw_epoch()));
                    self.dirty = ids;
                }
                Dirty::Walk(after, ids) => {
                    self.synced = Some((generation, world.draw_epoch()));
                    self.dirty = ids;
                    self.fire.walk = Some(after);
                }
            }
            return None;
        };
        let now = world.files().get(FILE).map(|f| (f.hash, std::sync::Arc::clone(&f.text)));
        self.file_seen = true;
        self.file = now.as_ref().map(|(h, _)| *h);
        let file_config = now.as_ref().map_or_else(|| Ok(Config::default()), |(_, t)| parse_config(t));
        let saved = sim.config().clone();
        let note = match &file_config {
            Ok(c) if *c == saved => None,
            _ => Some(Json::obj([
                ("note", Json::from("the save's elements config differs from the project's elements.json: the save's runs, as the saving run did, until the file changes")),
                ("saved_config_hash", Json::from(format!("{:016x}", saved.hash()))),
                ("file_config_hash", file_config.as_ref().map_or(Json::Null, |c| Json::from(format!("{:016x}", c.hash())))),
            ])),
        };
        self.base = Some(saved.clone());
        // The problems' messages, from the world (at most 256 read).
        for id in r.problem_ids.iter().take(MAX_PROBLEMS) {
            if let Some(Err(p)) = world.get(*id).map(|e| member(&saved, e)) {
                self.problems.insert(*id, p);
            }
        }
        self.problem_ids = r.problem_ids;
        self.sim = r.sim;
        self.fire = r.fire;
        match r.dirty {
            Dirty::All => {}
            Dirty::Ids(ids) => {
                self.synced = Some((generation, world.draw_epoch()));
                self.dirty = ids;
            }
            Dirty::Walk(after, ids) => {
                self.synced = Some((generation, world.draw_epoch()));
                self.dirty = ids;
                self.fire.walk = Some(after);
            }
        }
        note
    }

    /// `elementa_info`'s answer (bounded: a few KB, and work bounded by the node limit: one pass
    /// over the nodes; the grid's figures are the last update's).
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
                ("batch_ops", Json::from(w.batch_ops)),
                ("query_lookups", Json::from(w.query_lookups)),
                ("tick_ops_64_acts", Json::from(w.tick_ops(64, 0, 2))),
                ("note", Json::from("counted bounds, the same on every machine; a tick's feed is at most one batched remove and one add_many")),
            ]),
        ));
        if let Some(sim) = &self.sim {
            // (Kept by the crate as phases change: no pass over the nodes.)
            let count = sim.phase_counts();
            out.push(("tick", Json::from(sim.tick())));
            out.push(("nodes", Json::from(sim.nodes().len())));
            out.push(("burning", Json::from(count[1])));
            out.push(("burnt", Json::from(count[2])));
            out.push(("frozen", Json::from(count[3])));
            let wind = sim.wind();
            out.push(("wind_m_s", Json::arr([Json::from(wind.x), Json::from(wind.y), Json::from(wind.z)])));
            out.push(("ambient", Json::from(sim.ambient())));
            out.push(("crowded_cells", Json::from(self.crowded.0)));
            out.push(("most_in_a_cell", Json::from(self.crowded.1)));
            out.push(("moving_grid_ops_1_percent", Json::from(self.moving_1pc)));
            // A bound, counted without a pass (the exact count walks every node): the grid's own
            // entries and the most cells a changed node covers.
            out.push(("pending_grid_ops_at_most", Json::from(sim.pending_grid_ops_bound())));
            out.push(("pending_grid_ops_note", Json::from("a bound, not a count: what bringing the grid up to date at the next spread step costs at most (the exact figure needs a pass over every node)")));
            // The hash recorded after the last tick's step and destruction is the state now,
            // unless an act was asked for since (a load or a restart forgets both).
            let hash = match (self.hashes.back(), &self.last) {
                (Some((at, h)), Some((t, _))) if at == t && self.fire.pending.is_empty() => *h,
                _ => self.fire.hash(sim),
            };
            out.push(("hash", Json::from(format!("{hash:016x}"))));
        }
        out.push(("waiting_for_room", Json::from(self.fire.waiting.len())));
        if let Some(after) = self.fire.walk {
            out.push((
                "walk",
                Json::obj([
                    ("after_id", after.map_or(Json::Null, Json::from)),
                    ("per_tick", Json::from(WALK_PER_TICK)),
                    ("note", Json::from("every entity is being read, by id, a slice a tick (the first feed, a restart or a replacement); elementa_check answers when it ends")),
                ]),
            ));
        }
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
                    ("note", Json::from("wall time on this machine of everything Elementa's tick cost the engine thread (feed, step, fire's destruction, hash, events), of the last 64 ticks: a reading, not a result")),
                ]),
            ));
        }
        out.push((
            "acts",
            Json::obj([
                ("pending", Json::from(self.fire.pending.len())),
                ("applied", Json::from(self.acts_applied)),
                ("refused", Json::from(self.acts_failed)),
                ("dropped", Json::from(self.acts_dropped)),
            ]),
        ));
        out.push((
            "events",
            Json::obj([
                ("told", Json::from(self.told)),
                ("no_room", Json::from(self.untold)),
                ("no_module", Json::from(self.unheard)),
                ("most_a_tick", Json::from(MAX_TOLD)),
            ]),
        ));
        out.push((
            "fire_destroys",
            Json::obj([
                ("waiting", Json::from(self.fire.doomed.len())),
                ("destroyed", Json::from(self.destroyed_count)),
                ("charred", Json::from(self.charred_count)),
                ("refused", Json::from(self.destroy_refused)),
                ("most_a_tick", Json::from(MAX_DESTROY_PER_TICK)),
                ("entities_most_a_tick", Json::from(MAX_TAKEN_PER_TICK)),
                ("taken_in_parts", Json::from(self.parts_taken)),
            ]),
        ));
        if self.restarts > 0 {
            out.push(("restarts", Json::from(self.restarts)));
        }
        out.push(("full_feeds", Json::from(self.full_feeds)));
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
        out.push(("problems", Json::from(self.problem_ids.len())));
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
            let start = sim.nodes().partition_point(|n| n.id < after);
            for n in sim.nodes()[start..].iter().filter(|n| phase.is_none_or(|p| n.phase == p)) {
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

/// What fire can do to a thing of material `m`: 0 nothing (it never burns), 1 burn it and leave
/// it as it was, 2 char it, 3 take it with everything below it.
fn fire_effect(m: &specula_elementa::config::Material) -> i8 {
    match (m.ignite, m.burnt) {
        (None, _) => 0,
        (Some(_), Burnt::Kept) => 1,
        (Some(_), Burnt::Charred) => 2,
        (Some(_), Burnt::Gone) => 3,
    }
}

/// What fire can do to entity `e` under `config` ([`fire_effect`]); -1 when it is not tracked.
fn effect_on(config: &Config, e: &Entity) -> i8 {
    match member(config, e) {
        Ok(Some(w)) => config.materials.get(usize::from(w.material)).map_or(-1, fire_effect),
        _ => -1,
    }
}

/// The one rule for an `elements.json` write against other agents' claims (the lead,
/// 2026-11-25 and 2026-11-28): whether going from `old` to `new` lets fire newly take or alter
/// `e`. It does when `e` is tracked under `new` and was not under `old` (a tag newly mapped, an
/// `element` naming a material only `new` has), or when what fire can do to it grows: a
/// material made burnable, or what it leaves going from kept to charred or gone, or from
/// charred to gone, by the material's own change or by a tag mapped to another one.
pub fn fire_newly_reaches(old: &Config, new: &Config, e: &Entity) -> bool {
    let after = effect_on(new, e);
    after >= 0 && after > effect_on(old, e)
}

/// Whether going from `old` to `new` lets fire newly take `e` whole, with everything below it (its
/// fate rises to gone): the case of [`fire_newly_reaches`] that alters what lies below `e` too.
pub fn fire_newly_takes(old: &Config, new: &Config, e: &Entity) -> bool {
    fire_newly_reaches(old, new, e) && effect_on(new, e) == 3
}

/// Whether fire, under `config`, takes `e` whole when it burns out (it and everything below it):
/// its material leaves nothing and it is not fireproof itself. What is below it is not looked at
/// (a fireproof thing there, or more than [`MAX_WALK`], makes fire char it instead), since either
/// can be taken away later by a write the fire rule does not see: the rule counts what fire may
/// take, not what it would take today.
fn taken_whole(config: &Config, e: &Entity) -> bool {
    !fireproof(e) && effect_on(config, e) == 3
}

/// Whether a thing from `parent` up (by parent ids, at most the world's depth) is one fire takes
/// whole ([`taken_whole`]).
fn under_taken(config: &Config, world: &World, parent: Option<u64>) -> bool {
    let (mut at, mut depth) = (parent, 0);
    while let Some(id) = at.filter(|_| depth <= crate::world::MAX_DEPTH) {
        let Some(e) = world.get(id) else { return false };
        if taken_whole(config, e) {
            return true;
        }
        at = e.parent;
        depth += 1;
    }
    false
}

/// Entities below a thing the fire rule reads at most, looking for another agent's things in a
/// region claim; past it the write is refused (`check_ceiling`): a lead or the owner may make it.
pub const FIRE_RULE_READS: usize = MAX_WALK;

/// The fire rule (review 3 of the elements lane, M1; the lead's decision of 2026-11-25, "a write
/// may not turn fire on another agent's claimed things"): a write by `w` of an entity (its
/// `element` prop, a tag `elements.json` maps, its `fireproof` taken away, or a move under such a
/// thing) after which fire, under the running `config`, newly takes it whole, or a thing above it
/// whole, is refused `claimed` when that would take another agent's claimed thing below it (a
/// path claim on a thing below it, or a thing below it in a region claim), naming the claim, its
/// holder and the claimed thing. The thing itself, and what is above it, are the claims check's
/// own. Spawns are not looked at: a new thing has nothing below it. A lead and the owner are not
/// asked (the write policy does not call it for them), as for an `elements.json` write.
#[cfg(feature = "agent")]
pub(crate) fn fire_rule(config: &Config, claims: &crate::claims::Claims, world: &World, change: &crate::world::Change, w: crate::journal::Writer, now: std::time::Instant) -> Result<(), WorldError> {
    let crate::world::Change::Set { before, after, .. } = change else { return Ok(()) };
    if world.get(after.id).is_none() || !(taken_whole(config, after) || under_taken(config, world, after.parent)) {
        return Ok(());
    }
    // (Recorded without its state before: taken as newly taken.)
    let was = before.as_deref().is_some_and(|b| taken_whole(config, b) || under_taken(config, world, b.parent));
    if was {
        return Ok(());
    }
    let path = world.path_of(after.id);
    match claims.claimed_below(world, after.id, w, now, FIRE_RULE_READS) {
        crate::claims::ClaimedBelow::Free => Ok(()),
        crate::claims::ClaimedBelow::Claimed(c, id) => {
            let claimed = world.path_of(id);
            let message = format!(
                "after this write fire takes {path} whole when it burns out, with everything below it, and {claimed} below it is held by {}'s claim {}: a write that turns fire on another agent's claimed things is refused (a lead or the owner may make it; the holder may make its own things burnable)",
                c.owner, c.id
            );
            Err(crate::claims::Claims::refusal(c, now, message).with("entity_path", claimed.as_str()).with("burnable", path.as_str()))
        }
        crate::claims::ClaimedBelow::Ceiling(read) => Err(WorldError::new(
            "check_ceiling",
            format!("after this write fire takes {path} whole when it burns out; the fire rule read {read} things below it, its ceiling, looking for another agent's things in a region claim, and cannot say for the rest: a lead or the owner may make it"),
        )
        .with("read", read as u64)
        .with("ceiling", FIRE_RULE_READS as u64)
        .with("burnable", path.as_str())),
    }
}

/// Things a claims check reads in one step of its step job (each a lookup and a walk up its
/// parents; one under another's claim also what it is under both files).
pub const CLAIM_READS_PER_STEP: usize = 2_048;
/// The most a claims check reads; past it the write is refused (`check_ceiling`, saying how far
/// it read): a lead or the owner may make it.
pub const MAX_CLAIM_READS: usize = 1 << 20;

/// Where a claims check finds the things a new file could reach.
#[cfg(feature = "agent")]
enum Source {
    /// Things whose `element` is wrong under the running file (it may be right under the new).
    Ids(Vec<u64>),
    /// Things carrying a tag the two files map differently (newly, to another material, or no
    /// longer), from the world's tag index.
    Tag(String),
    /// Tracked things of a material (its index in the running file) fire can do more to.
    Nodes(BTreeSet<u16>),
    /// Things waiting for room, of such a material.
    Waiting(BTreeSet<u16>),
    /// Every persistent entity: while Elementa is still reading the world (its first feed), what
    /// is tracked does not yet say what the running file tracks.
    All,
}

/// A check of an `elements.json` write against other agents' claims, read in steps
/// ([`ClaimsCheck::read`]): the things the new file could reach, found by the sources above and
/// decided one by one by [`fire_newly_reaches`] under the claims that stop the writer, resolved
/// once (path claims by their root entity, met walking up parent ids; region claims by the
/// thing's position). What changes in the world between two steps is decided again
/// ([`ClaimsCheck::decide`] for each changed id), so the verdict is of the world as it is when
/// the write is applied.
#[cfg(feature = "agent")]
pub struct ClaimsCheck {
    old: Config,
    new: Config,
    sources: Vec<Source>,
    at: usize,
    after: Option<u64>,
    /// A claim on `/` stops the writer everywhere.
    everywhere: Option<u64>,
    /// Path claims' root entities → the claim.
    roots: BTreeMap<u64, u64>,
    /// The roots' ancestors → the claim below each: what fire newly taking would take a root.
    above: BTreeMap<u64, u64>,
    regions: Vec<(u64, crate::claims::Scope)>,
    /// Things refused so far → the claim that holds each (the lowest id is named).
    refused: BTreeMap<u64, u64>,
    /// While a region claim stops the writer: the things the new file lets fire newly take whole
    /// (with everything below them), each walked below once the sources are read
    /// (`below_todo`, `below`), and the things found below one of them inside a region claim →
    /// (the thing taken, the claim). Fire taking a thing alters what lies below it.
    taken: BTreeSet<u64>,
    below_todo: Vec<u64>,
    below: Vec<(u64, u64, usize)>,
    below_started: bool,
    under: BTreeMap<u64, (u64, u64)>,
    pub reads: usize,
    pub ceiling: bool,
}

#[cfg(feature = "agent")]
impl ClaimsCheck {
    /// The check of `text` written by `w` (or `None` when deleting `elements.json`, which reverts
    /// Elementa to [`Config::default`]), or `None` when there is nothing to check: no claim
    /// stops `w` where an entity is, or the text is not a file Elementa would run (its own
    /// refusal answers that).
    pub fn start(host: &Host, world: &World, generation: u64, claims: &crate::claims::Claims, w: crate::journal::Writer, now: std::time::Instant, text: Option<&str>) -> Option<ClaimsCheck> {
        let blocking: Vec<&crate::claims::Claim> = claims.stopping(w, now).into_iter().filter(|c| c.expires > now).collect();
        if blocking.is_empty() {
            return None;
        }
        let new = match text {
            Some(text) => parse_config(text).ok()?,
            None => Config::default(),
        };
        let old = host.config();
        let (mut everywhere, mut roots, mut regions) = (None, BTreeMap::new(), Vec::new());
        for c in &blocking {
            match &c.scope {
                crate::claims::Scope::Path(p) if p == "/" => everywhere = everywhere.or(Some(c.id)),
                crate::claims::Scope::Path(p) => {
                    if let Ok(id) = world.resolve(&crate::world::EntityKey::Path(p.clone())) {
                        roots.entry(id).or_insert(c.id);
                    }
                }
                region => regions.push((c.id, region.clone())),
            }
        }
        if everywhere.is_none() && roots.is_empty() && regions.is_empty() {
            // Only claims on project files or on paths no entity has: nothing fire can reach.
            return None;
        }
        // Tags the two files map differently, by material name and what fire does to it.
        let mapped = |c: &Config, t: &str| c.tag(t).and_then(|m| c.materials.get(usize::from(m))).map(|m| (m.name.clone(), fire_effect(m)));
        let mut tags: BTreeSet<&str> = new.tags.iter().map(|(t, _)| t.as_str()).collect();
        tags.extend(old.tags.iter().map(|(t, _)| t.as_str()));
        let changed: Vec<String> = tags.into_iter().filter(|t| mapped(&old, t) != mapped(&new, t)).map(str::to_owned).collect();
        // Materials (as the running file numbers them) the new file lets fire do more to.
        let rising: BTreeSet<u16> = old
            .materials
            .iter()
            .enumerate()
            .filter(|(_, m)| new.material(&m.name).and_then(|i| new.materials.get(usize::from(i))).is_some_and(|n| fire_effect(n) > fire_effect(m)))
            .map(|(i, _)| i as u16)
            .collect();
        let mut sources = vec![Source::Ids(host.problem_ids.iter().copied().collect())];
        if host.walking(world, generation).is_some() {
            sources.push(Source::All);
        } else {
            sources.extend(changed.into_iter().map(Source::Tag));
            if !rising.is_empty() {
                sources.push(Source::Nodes(rising.clone()));
                sources.push(Source::Waiting(rising));
            }
        }
        // The roots' ancestors (a few each), each with the claim below it.
        let mut above = BTreeMap::new();
        for (root, c) in &roots {
            let (mut at, mut depth) = (world.get(*root).and_then(|x| x.parent), 0);
            while let Some(p) = at.filter(|_| depth <= crate::world::MAX_DEPTH) {
                above.entry(p).or_insert(*c);
                at = world.get(p).and_then(|x| x.parent);
                depth += 1;
            }
        }
        Some(ClaimsCheck {
            old,
            new,
            sources,
            at: 0,
            after: None,
            everywhere,
            roots,
            above,
            regions,
            refused: BTreeMap::new(),
            taken: BTreeSet::new(),
            below_todo: Vec::new(),
            below: Vec::new(),
            below_started: false,
            under: BTreeMap::new(),
            reads: 0,
            ceiling: false,
        })
    }

    /// Whether a changed entity is one this check rests on (a path claim's root): then it starts
    /// again, since what lies below the root is no longer known.
    pub fn rests_on(&self, id: u64) -> bool {
        self.roots.contains_key(&id) || self.above.contains_key(&id)
    }

    /// The claim that stops the writer at `e`, if any: on its path or an ancestor's (by parent
    /// ids up to a root), or a region holding its position.
    fn blocked(&self, world: &World, e: &Entity) -> Option<u64> {
        if let Some(c) = self.everywhere {
            return Some(c);
        }
        let (mut at, mut depth) = (Some(e.id), 0);
        while let Some(id) = at.filter(|_| depth <= crate::world::MAX_DEPTH) {
            if let Some(c) = self.roots.get(&id) {
                return Some(*c);
            }
            at = world.get(id).and_then(|x| x.parent);
            depth += 1;
        }
        self.region_of(e)
    }

    /// The region claim holding `e`'s position, if any.
    fn region_of(&self, e: &Entity) -> Option<u64> {
        if self.regions.is_empty() {
            return None;
        }
        let p = e.world_position();
        self.regions.iter().find(|(_, s)| s.contains_point(p)).map(|(c, _)| *c)
    }

    /// Decides one entity as it is now: refused when the new file lets fire newly take or alter
    /// it and it is under another's claim (or fire would newly take it and a path claim's root
    /// lies below it, since what fire takes goes with what is below it); let go of otherwise.
    pub fn decide(&mut self, world: &World, id: u64) {
        self.reads += 1;
        let refuse = match world.get(id).filter(|e| !e.transient) {
            None => None,
            Some(e) => match self.blocked(world, e) {
                Some(c) => fire_newly_reaches(&self.old, &self.new, e).then_some(c),
                None => match self.above.get(&id) {
                    Some(c) => fire_newly_takes(&self.old, &self.new, e).then_some(*c),
                    None => None,
                },
            },
        };
        match refuse {
            Some(c) => self.refused.insert(id, c),
            None => self.refused.remove(&id),
        };
        if self.regions.is_empty() {
            return;
        }
        // What fire newly takes whole is walked below for region claims (once the sources are
        // read; at once when it is newly taken after that); a thing decided again is looked for
        // below what is taken by its parents.
        let e = world.get(id).filter(|e| !e.transient);
        let takes = e.is_some_and(|e| fire_newly_takes(&self.old, &self.new, e));
        if takes {
            if self.taken.insert(id) && self.below_started {
                self.below_todo.push(id);
            }
        } else {
            self.taken.remove(&id);
        }
        self.under.remove(&id);
        if let Some(e) = e {
            if let Some(c) = self.region_of(e) {
                let (mut at, mut depth) = (e.parent, 0);
                while let Some(p) = at.filter(|_| depth <= crate::world::MAX_DEPTH) {
                    if self.taken.contains(&p) {
                        self.under.insert(id, (p, c));
                        break;
                    }
                    at = world.get(p).and_then(|x| x.parent);
                    depth += 1;
                }
            }
        }
    }

    /// Reads up to `budget` more things from the sources; `true` when every source is read, or
    /// the ceiling ([`MAX_CLAIM_READS`]) is reached ([`ClaimsCheck::verdict`] says which).
    pub fn read(&mut self, host: &Host, world: &World, budget: usize) -> bool {
        let mut left = budget;
        while self.at < self.sources.len() {
            if self.reads >= MAX_CLAIM_READS {
                self.ceiling = true;
                return true;
            }
            if left == 0 {
                return false;
            }
            let room = left.min(MAX_CLAIM_READS - self.reads);
            let after = self.after;
            let from = after.map_or(std::ops::Bound::Unbounded, std::ops::Bound::Excluded);
            // The next ids of this source, each looked at (counted as read), and those of them to
            // decide.
            let (looked, todo): (Option<u64>, Vec<u64>) = match &self.sources[self.at] {
                Source::Ids(ids) => {
                    let start = after.map_or(0, |a| ids.partition_point(|x| *x <= a));
                    let next: Vec<u64> = ids[start..].iter().copied().take(room).collect();
                    (next.last().copied(), next)
                }
                Source::Tag(t) => {
                    let next: Vec<u64> = world.tagged_after(t, after).take(room).collect();
                    (next.last().copied(), next)
                }
                Source::All => {
                    let next: Vec<u64> = world.persistent_entities_between(after, u64::MAX).take(room).map(|e| e.id).collect();
                    (next.last().copied(), next)
                }
                Source::Nodes(mats) => {
                    let nodes = host.sim.as_ref().map_or(&[][..], |s| s.nodes());
                    let start = after.map_or(0, |a| nodes.partition_point(|n| n.id <= a));
                    let part = &nodes[start..(start + room).min(nodes.len())];
                    self.reads += part.len();
                    left -= part.len().min(left);
                    (part.last().map(|n| n.id), part.iter().filter(|n| mats.contains(&n.material)).map(|n| n.id).collect())
                }
                Source::Waiting(mats) => {
                    let part: Vec<(u64, u16)> = host.fire.waiting.range((from, std::ops::Bound::Unbounded)).take(room).map(|(id, w)| (*id, w.material)).collect();
                    self.reads += part.len();
                    left -= part.len().min(left);
                    (part.last().map(|p| p.0), part.iter().filter(|p| mats.contains(&p.1)).map(|p| p.0).collect())
                }
            };
            let Some(last) = looked else {
                self.at += 1;
                self.after = None;
                continue;
            };
            self.after = Some(last);
            if matches!(self.sources[self.at], Source::Ids(_) | Source::Tag(_) | Source::All) {
                // (Each is counted by `decide`.)
                left -= todo.len().min(left);
            }
            for id in todo {
                self.decide(world, id);
            }
        }
        self.read_below(world, left)
    }

    /// After the sources: what lies below each thing the new file lets fire newly take whole, read
    /// in id order, up to `left` entities (each counted), looking for things in a region claim.
    fn read_below(&mut self, world: &World, mut left: usize) -> bool {
        if self.regions.is_empty() {
            return true;
        }
        if !self.below_started {
            self.below_started = true;
            self.below_todo = self.taken.iter().rev().copied().collect();
        }
        loop {
            if self.reads >= MAX_CLAIM_READS {
                self.ceiling = true;
                return true;
            }
            if left == 0 {
                return false;
            }
            let Some(&(t, id, next)) = self.below.last() else {
                match self.below_todo.pop() {
                    Some(t) if self.taken.contains(&t) => self.below.push((t, t, 0)),
                    Some(_) => {}
                    None => return true,
                }
                continue;
            };
            // The next of its children, at most what is left of the step (a parent of very many
            // children is read over several steps).
            let part: Vec<u64> = world.children_of(Some(id)).skip(next).take(left).collect();
            if part.is_empty() {
                self.below.pop();
                continue;
            }
            if let Some(top) = self.below.last_mut() {
                top.2 += part.len();
            }
            for c in part {
                self.reads += 1;
                left = left.saturating_sub(1);
                let Some(e) = world.get(c).filter(|e| !e.transient) else { continue };
                if let Some(claim) = self.region_of(e) {
                    self.under.insert(c, (t, claim));
                }
                self.below.push((t, c, 0));
            }
        }
    }

    /// The answer, once read: refused (`claimed`, naming the lowest refused thing's claim, with
    /// `count`), or past the ceiling (`check_ceiling`, how far it read), else `Ok`.
    pub fn verdict(&self, world: &World, claims: &crate::claims::Claims, now: std::time::Instant) -> Result<(), WorldError> {
        // Things refused, and things in a region claim below one fire would newly take whole.
        let under = || self.under.iter().filter(|(_, (t, _))| self.taken.contains(t)).map(|(&id, &(_, c))| (id, c));
        let first = self.refused.iter().next().map(|(&id, &c)| (id, c));
        let pick = match (first, under().next()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let count = self.refused.len() + under().filter(|(id, _)| !self.refused.contains_key(id)).count();
        if let Some((id, cid)) = pick {
            let path = world.path_of(id);
            let e = match claims.get(cid) {
                Some(c) => crate::claims::Claims::refusal(
                    c,
                    now,
                    format!(
                        "this elements.json would let fire newly take or alter {path}, which {} holds claim {} on: a write that turns fire on another agent's claimed things is refused (a lead or the owner may make it; the holder may tag its own things)",
                        c.owner, c.id
                    ),
                ),
                None => WorldError::new("claimed", format!("this elements.json would let fire newly take or alter {path}, under claim {cid}")).with("claim", cid),
            };
            return Err(e.with("entity_path", path.as_str()).with("file", FILE).with("count", count as u64));
        }
        if self.ceiling {
            return Err(WorldError::new(
                "check_ceiling",
                format!("the claims check of this elements.json read {} things, its ceiling, and found none it would turn fire on; it cannot say for the rest: a lead or the owner may write it", self.reads),
            )
            .with("read", self.reads as u64)
            .with("ceiling", MAX_CLAIM_READS as u64)
            .with("file", FILE));
        }
        Ok(())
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

fn write_want(h: &mut StableHasher, w: &Want) {
    h.write_u32(u32::from(w.material));
    for v in [w.center.x, w.center.y, w.center.z, w.half.x, w.half.y, w.half.z] {
        h.write_f32(v);
    }
    for v in [w.fuel_s, w.heat, w.wet] {
        h.write_u8(u8::from(v.is_some()));
        h.write_f32(v.unwrap_or(0.0));
    }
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
    /// Elementa's tick (after physics): the change feed, the acts, the step, fire's destruction;
    /// then the tick's hash; what it has to tell the rules is heard at the next tick, as
    /// physics' events are.
    pub(crate) fn elementa_tick(&mut self) {
        let _z = specula_core::profile::zone("elementa");
        let started = std::time::Instant::now();
        if self.elementa_tick_body() {
            self.elementa.note_ms(started.elapsed().as_secs_f64() * 1000.0);
        }
        self.elementa_share_config();
    }

    /// The write policy's fire rule reads the config fire runs under from the swarm: brought up
    /// to date after each of Elementa's ticks, a load and a reset (a pointer compared when nothing
    /// changed).
    pub(crate) fn elementa_share_config(&mut self) {
        #[cfg(feature = "agent")]
        {
            let c = self.elementa.shared_config();
            if !std::sync::Arc::ptr_eq(&c, &self.swarm.fire) {
                self.swarm.fire = c;
            }
        }
    }

    /// [`Engine::elementa_tick`]'s work; `false` when nothing ran.
    fn elementa_tick_body(&mut self) -> bool {
        let tick = self.clock.tick();
        if !self.elementa.tick(&self.world, self.world_generation, self.clock.hz(), tick) {
            return false;
        }
        // Fire destroys what burnt out (the owner's word), at this one place in the tick.
        let doomed = self.elementa.take_doomed(&self.world);
        let destroyed = if doomed.is_empty() { Vec::new() } else { self.elementa_destroy(doomed, tick) };
        self.elementa.record_hash(tick);
        if self.elementa.events.is_empty() && destroyed.is_empty() {
            return true;
        }
        let told = self.elementa.told_events(&self.world, tick, destroyed);
        if self.logic.is_empty() {
            // No module to hear them: counted as such, never as a lack of room.
            self.elementa.note_told(0, 0, told.len() as u64);
            return true;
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
        self.elementa.note_told(said, unsaid, 0);
        true
    }

    /// Fire's own writes (`Exempt::Elementa`): each burnt-out thing deleted with what is below
    /// it, or charred, by id, each write checked for reserved data first (and refused there,
    /// traced); journaled under `elementa`, recorded in full so that `world_undo` brings a thing
    /// back (the claim's holder without force, as a lead may). Returns the `element` events
    /// `destroyed` to tell the rules.
    fn elementa_destroy(&mut self, doomed: Vec<Taken>, tick: u64) -> Vec<Value> {
        use crate::journal::Kind;
        use crate::world::{EntityKey, UpdateSpec};
        // What fire takes this tick, each entity deleted alone, what has nothing below it first:
        // a part of a thing larger than a tick takes ([`part_order`]: it is not told until it
        // goes), and a thing taken whole with everything below it. Journaled by whose each entity
        // is (review 3 of the elements lane, M2; the lead, 2026-11-28): each in the entry of the
        // holder of its own claim, the unclaimed in one of their own, so that an entry holds only
        // what one holder may undo, and that holder undoes it without force whatever else burned
        // that tick. An entity goes in an entry after everything below it: a tick makes one
        // entry a holder and a kind, and more only where holders alternate down one subtree.
        // (Which entry a deletion is in is the journal's; the simulation never reads a claim.)
        #[cfg(feature = "agent")]
        let now = std::time::Instant::now();
        #[cfg(feature = "agent")]
        let any_claims = !self.swarm.claims.is_empty();
        #[cfg(feature = "agent")]
        let holder = |world: &World, claims: &crate::claims::Claims, id: u64| -> Option<String> {
            if !any_claims {
                return None;
            }
            let e = world.get(id)?;
            claims.blocking_entity(&world.path_of(id), e.world_position(), crate::journal::Writer::new(AGENT, None), now).map(|c| c.owner.clone())
        };
        #[cfg(not(feature = "agent"))]
        let holder = |_world: &World, _claims: &(), _id: u64| -> Option<String> { None };
        // The plan, read from the world before any of it goes: each entity with the thing it is
        // taken for, its holder, its parent and how deep it lies; the things taken whole, told as
        // they go (their path and place before); the chars by holder.
        let mut plan: BTreeMap<u64, Planned> = BTreeMap::new();
        let mut wholes: BTreeMap<u64, (String, Vec3)> = BTreeMap::new();
        let mut chars: BTreeMap<Option<String>, Vec<u64>> = BTreeMap::new();
        for t in &doomed {
            let ids: Vec<u64> = match (t.whole, t.fate) {
                (false, _) => part_order(&self.world, t.id, t.count),
                (true, Fate::Gone) => {
                    if let Some(e) = self.world.get(t.id) {
                        wholes.insert(t.id, (self.world.path_of(t.id), e.world_position()));
                    }
                    let mut all = part_order(&self.world, t.id, usize::MAX);
                    all.push(t.id);
                    all
                }
                (true, _) => {
                    #[cfg(feature = "agent")]
                    let h = holder(&self.world, &self.swarm.claims, t.id);
                    #[cfg(not(feature = "agent"))]
                    let h = holder(&self.world, &self.swarm, t.id);
                    chars.entry(h).or_default().push(t.id);
                    continue;
                }
            };
            for id in ids {
                let Some(e) = self.world.get(id) else { continue };
                if plan.contains_key(&id) {
                    continue;
                }
                let (mut depth, mut at) = (0usize, e.parent);
                while let Some(p) = at.filter(|_| depth <= crate::world::MAX_DEPTH) {
                    depth += 1;
                    at = self.world.get(p).and_then(|x| x.parent);
                }
                #[cfg(feature = "agent")]
                let h = holder(&self.world, &self.swarm.claims, id);
                #[cfg(not(feature = "agent"))]
                let h = holder(&self.world, &self.swarm, id);
                plan.insert(id, Planned { root: t.id, part: !t.whole, holder: h, parent: e.parent, depth, below: 0 });
            }
        }
        // Each one's count of what is below it in the plan (it goes only after them).
        let parents: Vec<u64> = plan.values().filter_map(|p| p.parent).collect();
        for p in parents {
            if let Some(x) = plan.get_mut(&p) {
                x.below += 1;
            }
        }
        // What has nothing below it first: the deepest first, the lowest id first at each depth.
        let mut order: Vec<(usize, u64)> = plan.iter().map(|(id, p)| (p.depth, *id)).collect();
        order.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let holders: BTreeSet<Option<String>> = plan.values().map(|p| p.holder.clone()).collect();
        // Claim holders first (alphabetical), the unclaimed last: a claimed thing below an
        // unclaimed one goes in the same round.
        let holders: Vec<Option<String>> = holders.iter().filter(|h| h.is_some()).chain(holders.iter().filter(|h| h.is_none())).cloned().collect();
        let mut done: Vec<(u64, String, Vec3, Fate)> = Vec::new();
        let mut refused: Vec<(u64, WorldError)> = Vec::new();
        let mut deleted: Vec<u64> = Vec::new();
        let mut left: BTreeSet<u64> = plan.keys().copied().collect();
        let mut part_count = 0u64;
        while !left.is_empty() {
            let mut moved = false;
            for h in &holders {
                // This holder's entities whose every thing below has gone (or goes in this
                // entry before them), in the one order.
                let mut batch: Vec<u64> = Vec::new();
                for &(_, id) in &order {
                    let Some(parent) = plan.get(&id).filter(|p| p.below == 0 && p.holder == *h).map(|p| p.parent) else { continue };
                    if left.remove(&id) {
                        batch.push(id);
                        if let Some(up) = parent.and_then(|x| plan.get_mut(&x)) {
                            up.below -= 1;
                        }
                    }
                }
                if batch.is_empty() {
                    continue;
                }
                moved = true;
                // Its holder could not undo this entry alone if a thing in it lies below one
                // that goes in another entry (it comes back only under its parent): the notices
                // then say so instead of promising the undo.
                #[cfg(feature = "agent")]
                {
                    let mut alone = None;
                    let members: BTreeSet<u64> = batch.iter().copied().collect();
                    for id in &batch {
                        if let Some(parent) = plan.get(id).and_then(|p| p.parent).filter(|x| plan.contains_key(x) && !members.contains(x)) {
                            alone = Some(format!("{} went with {}, which fire took in another entry: it comes back only once that is back", self.world.path_of(*id), self.world.path_of(parent)));
                            break;
                        }
                    }
                    self.swarm.fire_unrestorable = alone;
                }
                let mut taken: Vec<u64> = Vec::new();
                let mut blocked: Vec<(u64, WorldError)> = Vec::new();
                self.world.exempt(&mut self.swarm, tick, crate::write_policy::Exempt::Elementa { kind: Kind::Delete }, |wd| {
                    for id in batch {
                        if wd.get(id).is_none() {
                            continue;
                        }
                        let mark = wd.mark();
                        match wd.delete(&EntityKey::Id(id), None).map(drop).and_then(|()| crate::write_policy::module_request(wd, mark)) {
                            Ok(()) => taken.push(id),
                            Err(e) => blocked.push((id, e)),
                        }
                    }
                });
                #[cfg(feature = "agent")]
                {
                    self.swarm.fire_unrestorable = None;
                }
                for id in taken {
                    deleted.push(id);
                    let Some(p) = plan.get(&id) else { continue };
                    if p.part {
                        part_count += 1;
                    }
                    if let Some((path, at)) = wholes.get(&id) {
                        done.push((id, path.clone(), *at, Fate::Gone));
                    }
                }
                // Refused (reserved data): what lies above it cannot go whole, so neither goes,
                // and the thing it was taken for leaves the queue.
                for (id, e) in blocked {
                    let mut at = Some(id);
                    while let Some(x) = at {
                        let Some(p) = plan.get(&x) else { break };
                        self.elementa.fire.doomed.remove(&p.root);
                        left.remove(&x);
                        at = p.parent;
                    }
                    refused.push((id, e));
                }
            }
            if !moved {
                // (Never: a plan read from one world has no cycle. A defence: nothing is left
                // half planned.)
                break;
            }
        }
        // The chars, an entry a holder.
        for ids in chars.into_values() {
            self.world.exempt(&mut self.swarm, tick, crate::write_policy::Exempt::Elementa { kind: Kind::Set }, |wd| {
                for id in ids {
                    let Some(at) = wd.get(id).map(Entity::world_position) else { continue };
                    let path = wd.path_of(id);
                    let mark = wd.mark();
                    let wrote = wd.update(&EntityKey::Id(id), UpdateSpec { color: Some(CHAR_COLOR), add_tags: vec![CHARRED_TAG.to_owned()], ..UpdateSpec::default() }, AGENT).map(drop);
                    match wrote.and_then(|()| crate::write_policy::module_request(wd, mark)) {
                        Ok(()) => done.push((id, path, at, Fate::Charred)),
                        Err(e) => refused.push((id, e)),
                    }
                }
            });
        }
        self.elementa.parts_taken += part_count;
        if let Some(sim) = self.elementa.sim.as_mut() {
            deleted.sort_unstable();
            deleted.dedup();
            self.elementa.fire.forget(sim, &deleted);
        }
        for (id, e) in refused {
            self.elementa.destroy_refused += 1;
            specula_core::trace_event!(&ELEMENTA, Warn, "elementa.destroy_refused", id = id, code = e.code, message = e.message.as_str());
        }
        let mut out = Vec::with_capacity(done.len());
        for (id, path, at, f) in done {
            match f {
                Fate::Gone => self.elementa.destroyed_count += 1,
                _ => {
                    self.elementa.fire.note_charred(id);
                    self.elementa.charred_count += 1;
                }
            }
            out.push(Value::map().with("kind", "destroyed").with("id", id).with("entity", path.as_str()).with("at", Value::from([at.x, at.y, at.z])).with("how", f.name()).with("tick", tick));
        }
        out
    }

    /// Whether `req` undoes only fire's entries, each on things inside claims `w` holds: the
    /// holder may undo those without `force` and without being a lead (the lead, 2026-11-25).
    #[cfg(feature = "agent")]
    pub(crate) fn fire_undo_by_holder(&self, req: &crate::journal::UndoRequest, w: crate::journal::Writer) -> bool {
        let Some(ids) = &req.ids else { return false };
        let now = std::time::Instant::now();
        !ids.is_empty()
            && ids.iter().all(|seq| {
                self.swarm.journal().entries().find(|e| e.seq == *seq).is_some_and(|e| &*e.by == AGENT && e.undone_by.is_none() && self.swarm.claims.holds_every(&self.world, &e.changes, w, now))
            })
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
