//! The engine side of effects and decals (docs/design/VFX.md): the effect library (built-ins and
//! the world's own), the `vfx` and `decal` components turned into a frame's particles, materials,
//! decals and lights within the `[vfx]` budgets, world-space emitter tracks, the GPU textures
//! effects use, and what sight packets and `vfx_info` report.
//!
//! **Never simulation.** Nothing here writes the world: `world_hash` is the same with effects on
//! or off (`--vfx off`). Particles are evaluated in closed form (`specula_scintilla::eval`) at the
//! frame's time, so a capture at a given `time_s` shows the same particles every time.
//!
//! **No allocation per frame once warm:** every buffer is kept and reused; the frame's output
//! buffers are taken by the renderer and handed back ([`Vfx::take_frame`], [`Vfx::put_frame`]).

use crate::sight::in_frame;
use crate::world::{Entity, World};
use specula_core::math::{Mat4, Vec3, Vec4};
use specula_core::Json;
use specula_gpu::{Gpu, PointLight, TextureFormat, TextureId, TextureSampler, TextureWrap, MAX_POINT_LIGHTS};
use specula_scintilla::budget::{allocate_steady, lod_keep, Candidate, Share};
use specula_scintilla::effect::{Effect, TextureRef};
use specula_scintilla::eval::{self, EmitterPlan, EvalStats, Instance, Placement, Track};
use specula_scintilla::{library, textures as builtin_textures, DecalMode, DecalSpec, Params, VfxError, VfxSpec};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::SystemTime;

/// Tag of the entities that hold the world's own effects (`props.vfx_effect`).
pub const EFFECT_TAG: &str = "vfx_effect";
/// Their props key.
pub const EFFECT_PROP: &str = "vfx_effect";
/// The group `vfx_set` writes effects under.
pub const LIBRARY_GROUP: &str = "vfx";
/// World effects the library reads (by path); more are reported and left out.
pub const MAX_WORLD_EFFECTS: usize = 256;
/// Effect and decal entries a sight packet lists (the rest are counted).
pub const MAX_PACKET_ITEMS: usize = 32;
/// Largest side of an effect texture loaded from the assets folder.
pub const MAX_ASSET_TEXTURE_SIDE: u32 = 2048;
/// Problems one frame keeps (deduplicated).
const MAX_PROBLEMS: usize = 8;

/// A component's error as tool text: `'field': message (allowed: ...)`, so `argument_error`
/// finds the field.
pub fn error_text(e: &VfxError) -> String {
    let mut s = format!("'{}': {}", e.field, e.message);
    if let Some(a) = &e.allowed {
        s.push_str(&format!(" (allowed: {a})"));
    }
    // A safety refusal keeps its own code (`argument_error` reads the marker).
    if e.code == "photosensitive" {
        s.push_str(" [error: photosensitive]");
    }
    s
}

/// `vfx`: an effect name, `{effect, params?, start?, to?, to_entity?}`, or `false` to remove it.
pub fn vfx_arg(args: &Json) -> Result<Option<Option<VfxSpec>>, String> {
    match args.get("vfx") {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Bool(false)) => Ok(Some(None)),
        Some(v) => VfxSpec::parse(v).map(|s| Some(Some(s))).map_err(|e| error_text(&e)),
    }
}

/// `decal`: a texture name, `{texture, size, ...}`, or `false` to remove it.
pub fn decal_arg(args: &Json) -> Result<Option<Option<DecalSpec>>, String> {
    match args.get("decal") {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Bool(false)) => Ok(Some(None)),
        Some(v) => DecalSpec::parse(v).map(|s| Some(Some(s))).map_err(|e| error_text(&e)),
    }
}

// ---------------------------------------------------------------------------------------------
// Budgets: perf.toml [vfx]

const ADAPTER_KINDS: [&str; 5] = ["integrated", "discrete", "virtual", "cpu", "other"];
const BUDGET_KEYS: [&str; 8] = ["max_particles", "max_work", "max_emitters", "max_decals", "fill_cap", "decal_fill_cap", "max_per_effect", "lights"];

/// What effects may cost per frame (perf.toml `[vfx]`, overridable per adapter kind).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Budget {
    /// Particles drawn per frame, all effects together.
    pub max_particles: u32,
    /// CPU work evaluating them may take per frame, in work units (about 10-20 ns each on the
    /// reference laptop; a plain particle costs 11, with noise 26, `stick` 29, both 179:
    /// `specula_scintilla::eval::work_per_particle`). Over it, the dearest and farthest thin.
    pub max_work: f32,
    /// Emitters evaluated per frame (nearest first).
    pub max_emitters: u32,
    /// Decals drawn per frame (nearest first).
    pub max_decals: u32,
    /// Estimated particle pixels per frame, in screens.
    pub fill_cap: f32,
    /// Screen area decal boxes may cover per frame, in screens, `lit` decals counting double
    /// (each covered pixel reconstructs the surface; a lit one also shades it with every light;
    /// the nearest decals win). About 2.7 ms per lit screen on the iGPU at 720p.
    pub decal_fill_cap: f32,
    /// What `vfx_check` allows one instance at its peak.
    pub max_per_effect: f32,
    /// Point lights effects may add (the frame's 16 are shared with the world's).
    pub lights: u32,
}

impl Budget {
    /// The defaults for an adapter kind: the iGPU (the reference) gets less.
    pub fn defaults(kind: &str) -> Budget {
        let low = kind != "discrete";
        Budget {
            max_particles: if low { 4000 } else { 6000 },
            max_work: if low { 100_000.0 } else { 160_000.0 },
            max_emitters: 512,
            max_decals: 256,
            fill_cap: if low { 1.5 } else { 3.0 },
            decal_fill_cap: if low { 1.0 } else { 3.0 },
            max_per_effect: 1500.0,
            lights: 4,
        }
    }

    fn apply(&mut self, table: &Json, section: &str) -> Result<(), String> {
        for (k, v) in table.as_object().ok_or(format!("[{section}] must be a table"))? {
            let int = |lo: u64, hi: u64| v.as_u64().filter(|n| (lo..=hi).contains(n)).ok_or(format!("[{section}] {k} must be a whole number from {lo} to {hi}"));
            let num = |lo: f64, hi: f64| v.as_f64().filter(|n| n.is_finite() && (lo..=hi).contains(n)).ok_or(format!("[{section}] {k} must be a number from {lo} to {hi}"));
            match k.as_str() {
                "max_particles" => self.max_particles = int(0, specula_gpu::MAX_PARTICLES as u64)? as u32,
                "max_work" => self.max_work = num(0.0, 1.0e8)? as f32,
                "max_emitters" => self.max_emitters = int(0, 65_536)? as u32,
                "max_decals" => self.max_decals = int(0, specula_gpu::MAX_DECALS as u64)? as u32,
                "fill_cap" => self.fill_cap = num(0.0, 100.0)? as f32,
                "decal_fill_cap" => self.decal_fill_cap = num(0.0, 100.0)? as f32,
                "max_per_effect" => self.max_per_effect = num(1.0, 1.0e6)? as f32,
                "lights" => self.lights = int(0, MAX_POINT_LIGHTS as u64)? as u32,
                other => return Err(format!("unknown key '{other}' in [{section}] (known: {})", BUDGET_KEYS.join(", "))),
            }
        }
        Ok(())
    }

    pub fn to_json(self) -> Json {
        Json::obj([
            ("max_particles", Json::from(self.max_particles)),
            ("max_work", Json::from(self.max_work)),
            ("max_emitters", Json::from(self.max_emitters)),
            ("max_decals", Json::from(self.max_decals)),
            ("fill_cap", Json::from(self.fill_cap)),
            ("decal_fill_cap", Json::from(self.decal_fill_cap)),
            ("max_per_effect", Json::from(self.max_per_effect)),
            ("lights", Json::from(self.lights)),
        ])
    }
}

/// perf.toml `[vfx]` as read: the base table and the adapter sections.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VfxTable {
    base: Vec<(String, Json)>,
    adapters: Vec<(String, Json)>,
}

impl VfxTable {
    pub fn parse(v: &Json) -> Result<VfxTable, String> {
        let mut t = VfxTable::default();
        for (k, x) in v.as_object().ok_or("[vfx] must be a table")? {
            if ADAPTER_KINDS.contains(&k.as_str()) {
                if x.as_object().is_none() {
                    return Err(format!("[vfx.{k}] must be a table"));
                }
                t.adapters.push((k.clone(), x.clone()));
            } else {
                t.base.push((k.clone(), x.clone()));
            }
        }
        for kind in ADAPTER_KINDS {
            t.try_budget(kind)?;
        }
        Ok(t)
    }

    fn try_budget(&self, kind: &str) -> Result<Budget, String> {
        let mut b = Budget::defaults(kind);
        b.apply(&Json::Obj(self.base.clone()), "vfx")?;
        if let Some((_, t)) = self.adapters.iter().find(|(k, _)| k == kind) {
            b.apply(t, &format!("vfx.{kind}"))?;
        }
        Ok(b)
    }

    /// The budget for an adapter kind.
    pub fn budget(&self, kind: &str) -> Budget {
        self.try_budget(kind).unwrap_or_else(|_| Budget::defaults(kind))
    }
}

// ---------------------------------------------------------------------------------------------
// The library

/// A world effect: a child of `/vfx` tagged [`EFFECT_TAG`] holding the effect in
/// `props.vfx_effect` (only there: a claim on `/vfx` covers the whole library).
#[derive(Clone, Debug)]
pub struct WorldEffect {
    pub effect: Arc<Effect>,
    pub id: u64,
    pub path: String,
    pub version: u64,
}

/// A composition: the effect that plays and everything else it carries, or why it plays nothing.
pub type Played = crate::effectus::Made;

/// A name and its composed arguments ([`crate::effectus::Split::composed`]: without the seed
/// and the volume) that the world plays: composed (or why it does not compose), or still being
/// composed on a worker. Kept until the project's effects or its palette change.
pub struct Composed {
    pub name: String,
    pub args: Option<Json>,
    /// `None` while a worker composes it.
    pub result: Option<Played>,
    key: u64,
    /// The pass it was last needed at (when full, the least recently needed go first).
    used: u64,
    /// Handed to a worker and not back yet.
    asked: bool,
    /// Flashes a second the analytic rule gives it at its own params, on the worker that made it.
    rule_hz: f32,
}

/// What the library keeps of one instance (a `vfx` component): which composition it plays,
/// worked out when its arguments changed. `hash`: its name and arguments without the seed and
/// the volume, hashed in place (no allocation) to see that they did not change; `slot`: `None`
/// while it is past [`crate::effectus::MAX_COMPOSED`].
struct Inst {
    hash: u64,
    /// Its composition's key ([`crate::effectus::key`]).
    key: u64,
    slot: Option<u64>,
    seen: u64,
}

/// Work the library wants done off the engine thread ([`Library::take_wanted`]).
pub enum Wanted {
    /// A composition.
    Compose { epoch: u64, slot: u64, name: String, args: Option<Json>, effects: Arc<crate::effectus::Effects> },
}

/// Whether an instance whose bounds are not known yet (its composition is not back) may be in
/// `view`: within [`CAPTURE_REACH_M`] (times its scale) of the view's frustum, from the entity and,
/// for beams, from their target.
fn near_view(world: &World, e: &Entity, spec: &VfxSpec, view: &View) -> bool {
    let p = e.world_position();
    let r = CAPTURE_REACH_M * Placement::from_model(&e.model().to_cols_array()).scale.max(1.0);
    let (mut lo, mut hi) = (p, p);
    if let Aim::At(t) = aim(world, e, spec) {
        let t = Vec3::new(t[0], t[1], t[2]);
        (lo, hi) = (lo.min(t), hi.max(t));
    }
    let pad = Vec3::new(r, r, r);
    view.sees(lo - pad, hi + pad)
}

/// How far from a capture's view an instance whose composition is not back is still waited for
/// (metres, times the entity's scale): farther ones are not drawn and not waited for.
pub const CAPTURE_REACH_M: f32 = 50.0;

/// Compositions the library has on the workers at once (an answer from before the project's
/// effects changed counts until it is back): the rest wait, oldest first, so a flood of
/// distinct compositions never floods the workers' queue.
pub const MAX_IN_FLIGHT: usize = 8;

/// Why an instance is not drawn this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NotDrawn {
    /// Its composition is on a worker, or waits its turn for one.
    Composing,
    /// Its arguments do not compose, or it names nothing.
    Refused,
    /// More distinct compositions play at once than the library holds.
    Over,
}

/// Built-in effects and the world's own, read again only when an effect entity changed; the
/// project's own effect files and the library of effects' entries, composed once per distinct
/// name and arguments the world plays, off the engine thread. An instance waits for its
/// composition and for nothing else (no flash verdict: the lead, 2026-11-25, "the flash check is
/// an author's tool; the governor is the guarantee").
#[derive(Default)]
pub struct Library {
    seen: Option<(u64, u64)>,
    /// The project's effect files and palette, read once per change of its files.
    project: Option<Arc<crate::effectus::Effects>>,
    /// Held compositions, by slot (slots are numbered in the order they were first needed).
    slots: BTreeMap<u64, Composed>,
    /// Slots by [`crate::effectus::key`].
    by_key: BTreeMap<u64, Vec<u64>>,
    next_slot: u64,
    /// Instances by entity id.
    inst: BTreeMap<u64, Inst>,
    /// Jobs on the workers now.
    in_flight: usize,
    /// Bumped whenever the compositions are forgotten (a worker's answer from before is dropped).
    epoch: u64,
    /// Passes counted, for which compositions were needed last.
    needed: u64,
    /// Instances past the limit, by id, as the pass now running finds them and as the last
    /// finished pass found them (reused).
    over: Vec<u64>,
    over_last: Vec<u64>,
    /// Instances that needed a slot while the library was full, this pass (reused).
    past: Vec<u64>,
    idle: Vec<(u64, u64)>,
    over_problem: Option<String>,
    /// Times an instance's key was worked out (its arguments split and sorted): once when its
    /// arguments change, never per tick or frame.
    pub keys_computed: u64,
    failed: BTreeMap<u64, (u64, String)>,
    ids: BTreeSet<u64>,
    pub effects: BTreeMap<String, WorldEffect>,
    /// Effect entities left out, and why.
    pub problems: Vec<String>,
    /// Bumped whenever the world's effects or the compositions change.
    pub revision: u64,
    /// Bumped whenever the world's effects change (they are published again).
    world_revision: u64,
    /// What this engine's tool handler reads on its callers' threads (one per engine).
    pub published: Arc<crate::effectus::Published>,
    published_at: Option<(usize, u64)>,
    /// The world's exposure as last published (the measured check, on callers' threads, draws at it).
    published_exposure: Option<u32>,
}

/// The effect a world entity holds, or why it holds none.
pub fn effect_of(e: &Entity) -> Result<Effect, String> {
    let v = e.props.get(EFFECT_PROP).ok_or_else(|| format!("'{}' is tagged {EFFECT_TAG} but has no props.{EFFECT_PROP}", e.name))?;
    Effect::parse(v).map_err(|err| format!("props.{EFFECT_PROP}.{}", error_text(&err).trim_start_matches('\'')))
}

/// A component's name and arguments without the seed and the volume, hashed where they are (in
/// any order, no allocation): what tells that an instance's composition did not change.
fn spec_hash(spec: &VfxSpec) -> u64 {
    let mut h = specula_core::hash::StableHasher::with_seed(0xEFF1);
    h.write_str(&spec.effect);
    let mut sum = 0u64;
    let mut n = 0u64;
    for (k, v) in spec.args.as_ref().and_then(Json::as_object).unwrap_or(&[]) {
        if crate::effectus::PER_INSTANCE.contains(&k.as_str()) {
            continue;
        }
        let mut p = specula_core::hash::StableHasher::with_seed(0xEFF2);
        p.write_str(k);
        specula_scintilla::component::hash_json(v, &mut p);
        sum = sum.wrapping_add(p.finish());
        n += 1;
    }
    h.write_u64(sum);
    h.write_u64(n);
    h.finish()
}

/// Whether a component's arguments are a composition's (its composed arguments: sorted, without
/// the seed and the volume), compared where they are (no allocation).
fn args_match(given: Option<&Json>, composed: Option<&Json>) -> bool {
    let mine = given.and_then(Json::as_object).unwrap_or(&[]);
    let theirs = composed.and_then(Json::as_object).unwrap_or(&[]);
    let mut n = 0;
    for (k, v) in mine {
        if crate::effectus::PER_INSTANCE.contains(&k.as_str()) {
            continue;
        }
        n += 1;
        if !theirs.iter().any(|(k2, v2)| k2 == k && v2 == v) {
            return false;
        }
    }
    n == theirs.len()
}

/// An instance's own `seed` argument, read where it is (as [`crate::effectus::split`] reads it).
fn own_seed(spec: &VfxSpec) -> Option<u32> {
    let v = spec.args.as_ref()?.as_object()?.iter().find(|(k, _)| k == "seed")?.1.as_f64()?;
    (v.is_finite() && v >= 0.0).then(|| v.min(f64::from(u32::MAX)) as u32)
}

impl Library {
    /// Reads the world's effects again if an effect entity changed since the last call, the
    /// project's effect files and palette if a file changed, and brings every instance's
    /// composition up to date: what is missing is asked of a worker
    /// ([`Library::take_wanted`]: the engine offloads it). Run every tick and frame (transient
    /// instances change without the draw record seeing them): a walk of the instances that
    /// allocates nothing once each has its key.
    pub fn refresh(&mut self, world: &World, generation: u64) {
        let files_changed = self.project_changed(world);
        let epoch = world.draw_epoch();
        if self.seen != Some((generation, epoch)) || files_changed {
            let stale = match self.seen.filter(|(g, _)| *g == generation).and_then(|(_, e)| world.draw_changes_since(e)) {
                None => true,
                Some(mut changed) => changed.any(|id| self.ids.contains(&id) || world.get(id).is_some_and(|x| x.tags.contains(EFFECT_TAG))),
            };
            self.seen = Some((generation, epoch));
            if stale {
                self.refresh_world(world);
            }
        }
        self.publish();
        let exposure = world.env().light.exposure;
        if self.published_exposure != Some(exposure.to_bits()) {
            self.published_exposure = Some(exposure.to_bits());
            self.published.set_exposure(exposure);
        }
        self.sync(world);
    }

    /// The project's effects and the world's, for this engine's callers' threads (when either
    /// changed).
    fn publish(&mut self) {
        let at = (self.project.as_ref().map_or(0, |p| Arc::as_ptr(p) as usize), self.world_revision);
        if self.published_at == Some(at) {
            return;
        }
        self.published_at = Some(at);
        let world: crate::effectus::WorldEffects = self.effects.iter().map(|(n, w)| (n.clone(), Arc::clone(&w.effect))).collect();
        self.published.set(self.effects(), Arc::new(world));
    }

    /// The project's effects (read once per change of its files).
    pub fn effects(&self) -> Arc<crate::effectus::Effects> {
        self.project.clone().unwrap_or_default()
    }

    /// Reads the project's effects again if its files changed; forgets the compositions when
    /// what they are made from changed (a file's text, the palette).
    fn project_changed(&mut self, world: &World) -> bool {
        let before = self.project.as_ref().map(|p| p.fingerprint);
        if !crate::effectus::Effects::current(&mut self.project, world) {
            return false;
        }
        if self.project.as_ref().map(|p| p.fingerprint) == before {
            return false;
        }
        self.forget_composed();
        true
    }

    fn forget_composed(&mut self) {
        self.slots.clear();
        self.by_key.clear();
        self.inst.clear();
        self.epoch += 1;
        self.revision += 1;
    }

    /// The slot holding a name and composed arguments, if any.
    fn find_slot(&self, key: u64, name: &str, composed: Option<&Json>) -> Option<u64> {
        self.by_key.get(&key)?.iter().copied().find(|s| self.slots.get(s).is_some_and(|c| c.name == name && c.args.as_ref() == composed))
    }

    /// The slot an instance plays, if its key is kept and its name and arguments are still
    /// that slot's (no allocation).
    fn slot_of(&self, id: u64, spec: &VfxSpec) -> Option<&Composed> {
        let s = self.inst.get(&id)?.slot?;
        self.slots.get(&s).filter(|c| c.name == spec.effect && args_match(spec.args.as_ref(), c.args.as_ref()))
    }

    /// See [`Library::refresh`]. At most [`crate::effectus::MAX_COMPOSED`] compositions: when
    /// full, those no instance plays any more go first (least recently needed, then by slot),
    /// never all at once; instances still past it are reported (vfx_info's library problems, and
    /// each frame's) and not drawn.
    fn sync(&mut self, world: &World) {
        self.needed += 1;
        let now = self.needed;
        let mut playing = 0usize;
        self.past.clear();
        self.over.clear();
        for e in world.fx_entities() {
            let Some(spec) = &e.vfx else { continue };
            if self.direct(spec) {
                continue;
            }
            playing += 1;
            let hash = spec_hash(spec);
            let kept = match self.inst.get_mut(&e.id) {
                Some(i) if i.hash == hash => {
                    i.seen = now;
                    match i.slot {
                        Some(s) if self.slots.get(&s).is_some_and(|c| c.name == spec.effect && args_match(spec.args.as_ref(), c.args.as_ref())) => Some(s),
                        Some(_) => None,
                        None => {
                            // Past the limit last pass: it waits for room.
                            self.past.push(e.id);
                            continue;
                        }
                    }
                }
                _ => None,
            };
            let slot = match kept {
                Some(s) => s,
                None => {
                    self.keys_computed += 1;
                    let composed = crate::effectus::split(spec.args.as_ref()).composed;
                    let key = crate::effectus::key(&spec.effect, composed.as_ref());
                    match self.find_slot(key, &spec.effect, composed.as_ref()) {
                        Some(s) => s,
                        None if self.slots.len() < crate::effectus::MAX_COMPOSED => self.hold(key, &spec.effect, composed, now),
                        None => {
                            self.inst.insert(e.id, Inst { hash, key, slot: None, seen: now });
                            self.past.push(e.id);
                            continue;
                        }
                    }
                }
            };
            let key = self.slots.get(&slot).map_or(0, |c| c.key);
            if let Some(i) = self.inst.get_mut(&e.id) {
                i.slot = Some(slot);
                i.hash = hash;
                i.key = key;
                i.seen = now;
            } else {
                self.inst.insert(e.id, Inst { hash, key, slot: Some(slot), seen: now });
            }
            self.use_slot(slot, now);
        }
        if !self.past.is_empty() {
            self.make_room(world, now);
        }
        // Instances no longer played (removed, or now a world effect's).
        if self.inst.len() > playing {
            self.inst.retain(|_, i| i.seen == now);
        }
        if self.over != self.over_last {
            self.revision += 1;
            self.over_problem = (!self.over.is_empty()).then(|| {
                let paths: Vec<String> = self.over.iter().take(4).map(|id| world.path_of(*id)).collect();
                format!(
                    "{} instances are not drawn: more than {} distinct effects with their arguments play at once (the seed and the volume don't count; first: {})",
                    self.over.len(),
                    crate::effectus::MAX_COMPOSED,
                    paths.join(", ")
                )
            });
            std::mem::swap(&mut self.over, &mut self.over_last);
        }
    }

    /// Marks a slot needed this pass.
    fn use_slot(&mut self, slot: u64, now: u64) {
        if let Some(c) = self.slots.get_mut(&slot) {
            c.used = now;
        }
    }

    /// Instances that needed a slot while the library was full: what no instance played this
    /// pass goes (least recently needed first, then by slot), as many as are needed and never
    /// more; those still past it are over (the order is the instances' by id).
    fn make_room(&mut self, world: &World, now: u64) {
        self.idle.clear();
        self.idle.extend(self.slots.iter().filter(|(_, c)| c.used < now).map(|(s, c)| (c.used, *s)));
        self.idle.sort_unstable();
        let room = crate::effectus::MAX_COMPOSED.saturating_sub(self.slots.len());
        let gone = self.idle.len().min(self.past.len().saturating_sub(room));
        for i in 0..gone {
            let (_, s) = self.idle[i];
            if let Some(c) = self.slots.remove(&s) {
                if let Some(v) = self.by_key.get_mut(&c.key) {
                    v.retain(|x| *x != s);
                    if v.is_empty() {
                        self.by_key.remove(&c.key);
                    }
                }
            }
        }
        if gone > 0 {
            self.revision += 1;
        }
        let past = std::mem::take(&mut self.past);
        for &id in &past {
            let Some(spec) = world.get(id).and_then(|e| e.vfx.as_ref()) else { continue };
            // Its composition held for another instance since: it plays that (no allocation).
            let key = self.inst.get(&id).map_or(0, |i| i.key);
            let held = self.by_key.get(&key).and_then(|v| v.iter().copied().find(|s| self.slots.get(s).is_some_and(|c| c.name == spec.effect && args_match(spec.args.as_ref(), c.args.as_ref()))));
            if let Some(slot) = held {
                if let Some(i) = self.inst.get_mut(&id) {
                    i.slot = Some(slot);
                }
                self.use_slot(slot, now);
                continue;
            }
            if self.slots.len() >= crate::effectus::MAX_COMPOSED {
                self.over.push(id);
                continue;
            }
            self.keys_computed += 1;
            let composed = crate::effectus::split(spec.args.as_ref()).composed;
            let key = crate::effectus::key(&spec.effect, composed.as_ref());
            let slot = match self.find_slot(key, &spec.effect, composed.as_ref()) {
                Some(s) => s,
                None => self.hold(key, &spec.effect, composed, now),
            };
            self.inst.insert(id, Inst { hash: spec_hash(spec), key, slot: Some(slot), seen: now });
            self.use_slot(slot, now);
        }
        self.past = past;
    }

    /// Distinct compositions held (composed or being composed).
    pub fn held(&self) -> usize {
        self.slots.len()
    }

    /// Instances not drawn because their composition cannot be held, said once for all of them.
    pub fn over_problem(&self) -> Option<&str> {
        self.over_problem.as_deref()
    }

    fn hold(&mut self, key: u64, name: &str, composed: Option<Json>, now: u64) -> u64 {
        let effects = self.effects();
        let found = crate::effectus_compose::stored_with_rule(name, composed.as_ref(), &effects);
        let (result, rule_hz) = match found {
            Some((m, hz)) => (Some(m), hz),
            None => (None, 0.0),
        };
        self.next_slot += 1;
        let s = self.next_slot;
        self.by_key.entry(key).or_default().push(s);
        self.slots.insert(s, Composed { name: name.to_owned(), args: composed, result, key, used: now, asked: false, rule_hz });
        s
    }

    /// The work to do off the engine thread now, oldest first, up to [`MAX_IN_FLIGHT`] jobs on
    /// the workers at once (the engine offloads each; its answer comes back through
    /// [`Library::arrived`] or [`Library::checked`]). Nothing is lost by waiting: what is not
    /// taken now is taken by a later call.
    pub fn take_wanted(&mut self) -> Vec<Wanted> {
        let mut out = Vec::new();
        if self.in_flight >= MAX_IN_FLIGHT {
            return out;
        }
        let epoch = self.epoch;
        let effects = self.project.clone();
        for (s, c) in self.slots.iter_mut().filter(|(_, c)| c.result.is_none() && !c.asked) {
            if self.in_flight >= MAX_IN_FLIGHT {
                return out;
            }
            c.asked = true;
            self.in_flight += 1;
            out.push(Wanted::Compose { epoch, slot: *s, name: c.name.clone(), args: c.args.clone(), effects: effects.clone().unwrap_or_default() });
        }
        out
    }

    /// Compositions asked for and not back yet (a capture waits for them).
    pub fn composing(&self) -> usize {
        self.slots.values().filter(|c| c.result.is_none()).count()
    }

    /// Instances near one of `views` whose composition is not back yet (on a worker, or waiting
    /// its turn): what a capture of those views waits for, and nothing else (review 2 of the
    /// particle lane, finding 9: a capture of empty space waited 11.4 s for effects 4 km away).
    /// "Near": within [`CAPTURE_REACH_M`] (times the entity's scale) of the view's frustum, from
    /// the entity and, for beams, from their target (a composition's own bounds are not known
    /// until it is back). A walk of the world's effect entities, with no allocation.
    pub fn composing_near(&self, world: &World, views: &[View]) -> usize {
        world
            .fx_entities()
            .filter(|e| {
                let Some(spec) = &e.vfx else { return false };
                self.played(e.id, spec) == Err(NotDrawn::Composing) && views.iter().any(|v| near_view(world, e, spec, v))
            })
            .count()
    }

    /// Jobs on the workers now (at most [`MAX_IN_FLIGHT`]).
    pub fn in_flight(&self) -> usize {
        self.in_flight
    }

    /// A composition a worker made, with what the analytic flash rule says of it there (its
    /// flashes a second at its own params: `effectus_compose::job`): held if it is still wanted
    /// (an older one, from before the project's effects changed, is dropped). The rule's figure
    /// is a property reported with it (`vfx_info`, the frame's problems), never a gate.
    pub fn arrived(&mut self, epoch: u64, slot: u64, made: Played, rule_hz: f32) {
        self.in_flight = self.in_flight.saturating_sub(1);
        if epoch != self.epoch {
            return;
        }
        if let Some(c) = self.slots.get_mut(&slot).filter(|c| c.result.is_none()) {
            c.result = Some(made);
            c.rule_hz = rule_hz;
            c.asked = false;
            self.revision += 1;
        }
    }

    /// Does every wanted job here, now: tests only (the engine offloads them).
    #[cfg(test)]
    pub fn compose_wanted_now(&mut self) {
        loop {
            let wanted = self.take_wanted();
            if wanted.is_empty() {
                return;
            }
            for w in wanted {
                match w {
                    Wanted::Compose { epoch, slot, name, args, effects } => {
                        let (made, hz) = crate::effectus_compose::job(&name, args.as_ref(), &effects);
                        self.arrived(epoch, slot, made, hz);
                    }
                }
            }
        }
    }

    /// Whether a component plays a world effect as it is (no composition).
    fn direct(&self, spec: &VfxSpec) -> bool {
        spec.args.is_none() && !self.project.as_ref().is_some_and(|p| p.files.contains_key(&spec.effect)) && self.effects.contains_key(&spec.effect)
    }

    /// An instance's composition (composed or not yet), if the library holds one for it.
    fn slot_any(&self, id: u64, spec: &VfxSpec) -> Option<&Composed> {
        if let Some(c) = self.slot_of(id, spec) {
            return Some(c);
        }
        // Not synced since it changed (a tool's call): looked up by its key.
        let composed = crate::effectus::split(spec.args.as_ref()).composed;
        let s = self.find_slot(crate::effectus::key(&spec.effect, composed.as_ref()), &spec.effect, composed.as_ref())?;
        self.slots.get(&s)
    }

    /// An instance's composition, if it is composed.
    pub fn composed(&self, id: u64, spec: &VfxSpec) -> Option<&Composed> {
        self.slot_any(id, spec).filter(|c| c.result.is_some())
    }

    /// The effect an instance plays (a world effect, or its composition); `None` when it names nothing, its
    /// arguments don't compose, or its composition is not back yet ([`Library::why`]).
    pub fn resolve(&self, id: u64, spec: &VfxSpec) -> Option<&Arc<Effect>> {
        if self.direct(spec) {
            return self.effects.get(&spec.effect).map(|w| &w.effect);
        }
        self.slot_any(id, spec)?.result.as_ref()?.as_ref().ok().map(|r| &r.0)
    }

    /// What an instance draws: its effect once composed (a world effect at once); else why not.
    /// Nothing else is waited for: no flash verdict gates drawing (the governor, stage 1c, is
    /// what holds a drawn frame under the limit).
    pub fn played(&self, id: u64, spec: &VfxSpec) -> Result<&Arc<Effect>, NotDrawn> {
        let effect = if self.direct(spec) {
            self.effects.get(&spec.effect).map(|w| &w.effect).ok_or(NotDrawn::Refused)?
        } else {
            let Some(c) = self.slot_of(id, spec) else {
                return Err(if self.inst.get(&id).is_some_and(|i| i.slot.is_none()) { NotDrawn::Over } else { NotDrawn::Composing });
            };
            match &c.result {
                None => return Err(NotDrawn::Composing),
                Some(Err(_)) => return Err(NotDrawn::Refused),
                Some(Ok((e, _))) => e,
            }
        };
        Ok(effect)
    }

    /// What the analytic flash rule said of an instance's composition where it was made (its
    /// flashes a second at its own params), when it is over the limit: reported, never a gate.
    pub fn rule_over(&self, id: u64, spec: &VfxSpec) -> Option<f32> {
        self.slot_of(id, spec).map(|c| c.rule_hz).filter(|hz| *hz > specula_scintilla::effect::MAX_FLASH_HZ)
    }

    /// Compositions the analytic flash rule says flash (vfx_info names them), by name.
    pub fn rule_flashing(&self) -> impl Iterator<Item = (&str, f32)> + '_ {
        self.slots.values().filter(|c| c.result.as_ref().is_some_and(Result::is_ok) && c.rule_hz > specula_scintilla::effect::MAX_FLASH_HZ).map(|c| (c.name.as_str(), c.rule_hz))
    }

    /// Whether an instance's particles are kept where they were born (`None`: not known yet,
    /// while its composition is not back).
    pub fn world_space_of(&self, id: u64, spec: &VfxSpec) -> Option<bool> {
        if self.direct(spec) {
            return self.effects.get(&spec.effect).map(|w| w.effect.world_space());
        }
        match &self.slot_of(id, spec)?.result {
            None => None,
            Some(Ok((e, _))) => Some(e.world_space()),
            Some(Err(_)) => Some(false),
        }
    }

    /// The composite an instance plays (its decal, sound and seed), when it is composed.
    pub fn composite(&self, id: u64, spec: &VfxSpec) -> Option<&Arc<specula_effectus::Composite>> {
        self.slot_any(id, spec)?.result.as_ref()?.as_ref().ok().map(|r| &r.1)
    }

    /// The decal an instance's composition carries, as a frame draws it: its spec (living from
    /// the effect's start), its uv rect (one cell of an atlas of variants, the cell and its
    /// mirror picked by the instance's seed: [`specula_effectus::DecalVariants`]; the whole rect
    /// without variants) and its model (at the entity, turned by its yaw only, level on the
    /// ground: [`composite_decal_model`]). `None` while it is not composed or has no decal.
    pub fn composed_decal(&self, e: &Entity, spec: &VfxSpec) -> Option<(DecalSpec, [f32; 4], Mat4)> {
        let c = self.composite(e.id, spec)?;
        let d = c.decal.as_ref()?;
        let uv = c.decal_variants.map_or(d.uv, |var| var.uv(d.uv, self.seed_of(e.id, spec)));
        Some((DecalSpec { start: Some(spec.start.unwrap_or(0.0)), ..d.clone() }, uv, composite_decal_model(&e.model(), d.size)))
    }

    /// The seed an instance plays with (its own `seed` argument, else its composition's).
    pub fn seed_of(&self, id: u64, spec: &VfxSpec) -> u32 {
        crate::effectus::instance_seed(spec.params.seed, own_seed(spec), self.composite(id, spec).map(|c| &**c))
    }

    /// Why an instance plays nothing.
    pub fn why(&self, id: u64, spec: &VfxSpec) -> String {
        let mut s = String::new();
        self.write_why(id, spec, &mut s);
        s
    }

    /// Writes why an instance plays nothing (into a frame's reused buffer).
    pub fn write_why(&self, id: u64, spec: &VfxSpec, out: &mut String) {
        use std::fmt::Write;
        match self.played(id, spec) {
            Ok(_) => out.push_str("composed"),
            Err(NotDrawn::Composing) => out.push_str("being composed off the engine thread (drawn when it is ready, a frame or two)"),
            Err(NotDrawn::Over) => {
                let _ = write!(out, "not drawn: more than {} distinct effects with their arguments play at once", crate::effectus::MAX_COMPOSED);
            }
            Err(NotDrawn::Refused) => match self.slot_any(id, spec).and_then(|c| c.result.as_ref()) {
                Some(Err(r)) => out.push_str(&r.line()),
                _ => {
                    let _ = write!(out, "no effect named '{}' (vfx_get and effectus_list list them)", spec.effect);
                }
            },
        }
    }

    fn refresh_world(&mut self, world: &World) {
        let root = world.find_path(&format!("/{LIBRARY_GROUP}")).ok();
        let tagged: Vec<&Entity> = world.persistent_entities().filter(|e| e.tags.contains(EFFECT_TAG)).collect();
        self.ids = tagged.iter().map(|e| e.id).chain(root).collect();
        let mut problems = Vec::new();
        // Only the library's children are effects: an effect tagged anywhere else can't shadow
        // one (and claims on /vfx cover every effect).
        let outside: Vec<&&Entity> = tagged.iter().filter(|e| root.is_none() || e.parent != root).collect();
        for e in outside.iter().take(4) {
            problems.push(format!("{}: tagged {EFFECT_TAG} outside /{LIBRARY_GROUP} (ignored: world effects are the children of /{LIBRARY_GROUP}; vfx_set makes them)", world.path_of(e.id)));
        }
        if outside.len() > 4 {
            problems.push(format!("{} more entities tagged {EFFECT_TAG} outside /{LIBRARY_GROUP} (ignored)", outside.len() - 4));
        }
        let mut ents: Vec<(String, &Entity)> = tagged.iter().filter(|e| root.is_some() && e.parent == root).map(|e| (world.path_of(e.id), *e)).collect();
        ents.sort_by(|a, b| a.0.cmp(&b.0));
        if ents.len() > MAX_WORLD_EFFECTS {
            problems.push(format!("{} world effects; only the first {MAX_WORLD_EFFECTS} by path are used", ents.len()));
            ents.truncate(MAX_WORLD_EFFECTS);
        }
        let mut next: BTreeMap<String, WorldEffect> = BTreeMap::new();
        for (path, e) in ents {
            if library::builtin(&e.name).is_some() {
                problems.push(format!("{path}: '{}' is a built-in effect's name (world effects can't replace built-ins; rename it)", e.name));
                continue;
            }
            if next.contains_key(&e.name) {
                problems.push(format!("{path}: a second effect named '{}' (the first by path is used)", e.name));
                continue;
            }
            // Unchanged entities keep their parsed effect (its Arc) or their failure: no parse.
            if let Some(old) = self.effects.get(&e.name).filter(|o| o.id == e.id && o.version == e.version) {
                next.insert(e.name.clone(), WorldEffect { effect: Arc::clone(&old.effect), id: e.id, path, version: e.version });
                continue;
            }
            if let Some((_, m)) = self.failed.get(&e.id).filter(|(v, _)| *v == e.version) {
                problems.push(format!("{path}: {m}"));
                continue;
            }
            match effect_of(e) {
                Ok(effect) => {
                    self.failed.remove(&e.id);
                    next.insert(e.name.clone(), WorldEffect { effect: Arc::new(effect), id: e.id, path, version: e.version });
                }
                Err(m) => {
                    problems.push(format!("{path}: {m}"));
                    self.failed.insert(e.id, (e.version, m));
                }
            }
        }
        let changed = next.len() != self.effects.len() || next.iter().zip(&self.effects).any(|((a, x), (b, y))| a != b || x.id != y.id || x.version != y.version);
        if changed {
            self.revision += 1;
            self.world_revision += 1;
        }
        self.effects = next;
        self.problems = problems;
        let live: BTreeSet<u64> = self.ids.clone();
        self.failed.retain(|id, _| live.contains(id));
    }

    /// An effect by name, without arguments: a built-in, or the world's (see [`Library::resolve`]
    /// for what a component plays).
    pub fn get(&self, name: &str) -> Option<&Arc<Effect>> {
        library::builtin(name).or_else(|| self.effects.get(name).map(|w| &w.effect))
    }

    /// Every effect name, built-ins first, then the world's (by name).
    pub fn names(&self) -> impl Iterator<Item = &str> {
        library::BUILTIN.iter().map(|(n, _)| *n).chain(self.effects.keys().map(String::as_str))
    }

    pub fn len(&self) -> usize {
        library::BUILTIN.len() + self.effects.len()
    }

    pub fn is_empty(&self) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------------------------
// The write policy's effect rules

/// Whether `path` is the library group or inside it.
fn under_library(path: &str) -> bool {
    path.strip_prefix('/').and_then(|p| p.strip_prefix(LIBRARY_GROUP)).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Whether a change touches the effect library, which only vfx_set writes
/// ([`crate::write_policy::Rule::Vfx`]): anything in `/vfx` (made, changed, moved in or out,
/// removed), or an entity given the `vfx_effect` tag anywhere (the tag marks a world effect, and
/// world effects are `/vfx`'s children, so a claim on `/vfx` covers them all). Removing an entity
/// tagged outside `/vfx` (never an effect: a loaded world's leftovers) is anyone's.
pub fn touches_library(change: &crate::world::Change) -> bool {
    use crate::world::Change;
    let tagged = |e: &Entity| e.tags.contains(EFFECT_TAG);
    match change {
        Change::Spawn { path, after } => under_library(path) || tagged(after),
        Change::Set { path, prev_path, before, after } => {
            under_library(path) || prev_path.as_deref().is_some_and(under_library) || (tagged(after) && !before.as_deref().is_some_and(tagged))
        }
        Change::Delete { path, .. } | Change::Pose { path, .. } => under_library(path),
        Change::Env { .. } | Change::Camera { .. } | Change::File { .. } => false,
    }
}

/// Distinct (effect, params) flash checks one write may ask for (each up to about half a
/// millisecond); a write past it is refused (`too_many_effect_params`).
pub const MAX_WRITE_FLASH_CHECKS: usize = 64;

/// **The effect rules of the write policy**, on the changes of every checked writer (agents'
/// commits under every [`crate::write_policy::Rule`], what agents ask the hosted game, a module
/// or a live Lex run to do, and modules' own requests), against the world as written. **A write
/// is judged only by what is the same whenever it is asked** (the lead, 2026-11-25): a function
/// of the write and the world, never of a cache, a worker or a clock, and it never composes.
///
/// - an effect instance (a `vfx` component) made or changed must name an effect there is (a
///   project effect file, a child of `/vfx` that parses, or an entry of the library of effects),
///   else `unknown_effect` (or `invalid_effect_file`), and its `args` must be the entry's, in
///   their units and ranges, else `invalid_effect_args`;
/// - **a world effect** (`/vfx`, its definition in the world) played with params must stay
///   within 3 flashes a second by the analytic rule (`specula_scintilla::flash`, a pure function
///   of the effect and the params), else `photosensitive`; an effect the library gains or
///   changes must stay so for every instance already playing it with params;
/// - **a project effect or a library entry** is accepted on its names, units and ranges alone:
///   the rule needs the composed effect, which is made on a worker, where the rule's figure is
///   recorded with the composition and reported (`vfx_info`, the frame's problems), never a
///   gate. An agent's own call is checked before it gets here, on its connection thread
///   (`crate::effectus_compose::on_caller`).
///
/// Nothing at drawing waits for or is refused by a flash check: the guarantee that a player is
/// not shown a flash is the governor's (stage 1c).
pub fn write_rules(world: &World, changes: &[crate::world::Change]) -> Result<(), crate::world::WorldError> {
    use crate::world::{Change, WorldError};
    let none = params_key(&Params::default());
    let root = world.find_path(&format!("/{LIBRARY_GROUP}")).ok();
    let world_effect = |name: &str| -> Option<Arc<Effect>> {
        world
            .find_path(&format!("/{LIBRARY_GROUP}/{name}"))
            .ok()
            .and_then(|id| world.get(id))
            .filter(|e| root.is_some() && e.parent == root && e.tags.contains(EFFECT_TAG))
            .and_then(|e| effect_of(e).ok())
            .map(Arc::new)
    };
    // The project's effects (lent by the write policy: a pointer, read once per change of the
    // files), taken once per write when a component needs them.
    let mut project: Option<Arc<crate::effectus::Effects>> = None;
    // Names and arguments checked once per write (the entry and its arguments' names, units and
    // ranges, a few microseconds each); `Ok(true)`: a world effect.
    let mut found: BTreeMap<u64, Result<bool, crate::effectus::Refusal>> = BTreeMap::new();
    let mut checked: Vec<(u64, [u32; 9])> = Vec::new();
    let mut flashes = |name: u64, effect: &Effect, params: &Params| -> Result<Option<f32>, WorldError> {
        let key = params_key(params);
        if key == none || checked.iter().any(|(n, k)| *n == name && *k == key) {
            return Ok(None);
        }
        if checked.len() >= MAX_WRITE_FLASH_CHECKS {
            return Err(WorldError::new("too_many_effect_params", format!("this write plays effects with more than {MAX_WRITE_FLASH_CHECKS} different params, each checked for flashing: split it")));
        }
        checked.push((name, key));
        let hz = specula_scintilla::flash::flash(effect, params).hz;
        Ok((hz > specula_scintilla::effect::MAX_FLASH_HZ).then_some(hz))
    };
    for c in changes {
        let (path, after, before) = match c {
            Change::Spawn { path, after } => (path, after, None),
            Change::Set { path, before, after, .. } => (path, after, before.as_deref()),
            _ => continue,
        };
        // An instance made or changed.
        if let Some(spec) = after.vfx.as_ref().filter(|s| before.is_none_or(|b| b.vfx.as_ref() != Some(*s))) {
            let p = Arc::clone(project.get_or_insert_with(|| crate::effectus::effects_for(world)));
            let key = crate::effectus::key(&spec.effect, spec.args.as_ref());
            let r = match found.get(&key) {
                Some(r) => r.clone(),
                None => {
                    let r = crate::effectus::check(&spec.effect, spec.args.as_ref(), &p, |n| world_effect(n).is_some()).map(|is| matches!(is, crate::effectus::Is::World));
                    found.insert(key, r.clone());
                    r
                }
            };
            let world_named = r.map_err(|r| r.to_world_error().with("path", path.clone()))?;
            // The analytic rule where it needs no composition: a world effect with params.
            if world_named && params_key(&spec.params) != none {
                let effect = world_effect(&spec.effect).ok_or_else(|| WorldError::new("unknown_effect", format!("'vfx.effect': the world effect '{}' does not parse", spec.effect)).with("path", path.clone()).with("field", "vfx.effect"))?;
                if let Some(hz) = flashes(crate::effectus::key(&spec.effect, None), &effect, &spec.params)? {
                    return Err(crate::effectus_compose::photosensitive(&spec.effect, hz).with("path", path.clone()));
                }
            }
            if let Some(id) = spec.to_entity {
                target_rule(world, path, &after.name, after.transient, id)?;
            }
        }
        // A library effect gained or changed: every instance already playing it with params.
        let library_effect = under_library(path) && after.tags.contains(EFFECT_TAG) && root.is_some() && after.parent == root;
        if library_effect && before.is_none_or(|b| b.props.get(EFFECT_PROP) != after.props.get(EFFECT_PROP) || b.name != after.name) {
            let Ok(effect) = effect_of(after) else { continue };
            // At its default params the analytic rule held it when it was parsed (`effect_of`);
            // the measured check is an author's tool, run on the caller's thread by vfx_set before
            // the write is handed over, never here (the lead, 2026-11-25).
            let mut playing: Vec<String> = Vec::new();
            for x in world.fx_entities() {
                let Some(v) = x.vfx.as_ref().filter(|v| v.effect == after.name && v.args.is_none()) else { continue };
                if flashes(crate::effectus::key(&after.name, None) ^ 1, &effect, &v.params)?.is_some() {
                    playing.push(world.path_of(x.id));
                }
            }
            if !playing.is_empty() {
                return Err(WorldError::new(
                    "photosensitive",
                    format!(
                        "'{}' changed this way would flash more than 3 times a second where it plays with these params: {} (WCAG 2.3.1); change those instances' params first, or keep the effect calmer",
                        after.name,
                        playing.iter().take(8).cloned().collect::<Vec<_>>().join(", ")
                    ),
                )
                .with("path", path.clone()));
            }
        }
    }
    Ok(())
}

/// The target rule of [`write_rules`]: an instance's `vfx.to_entity` must name an entity the
/// world has once the write is done (an id nobody holds yet would be taken by whatever is
/// spawned under it next), and an instance saved with the world (not transient) must not aim at
/// a transient entity: those are never saved, and their ids name other entities after a load.
fn target_rule(world: &World, path: &str, name: &str, transient: bool, id: u64) -> Result<(), crate::world::WorldError> {
    use crate::world::WorldError;
    match world.get(id) {
        None => Err(WorldError::new("not_found", format!("'vfx.to_entity': there is no entity {id} for '{name}''s beams to aim at (world_find gives ids; 'to' takes a point)"))
            .with("path", path.to_owned())
            .with("field", "vfx.to_entity")
            .with("id", id)),
        Some(t) if t.transient && !transient => Err(WorldError::new(
            "transient_target",
            format!("'vfx.to_entity': entity {id} is transient (a game's presentation, never saved, and its id names another entity after a load), so '{name}', which is saved, can't aim at it; aim from a transient entity, or at a point with 'to'"),
        )
        .with("path", path.to_owned())
        .with("field", "vfx.to_entity")
        .with("id", id)),
        Some(_) => Ok(()),
    }
}

/// Where an instance's beams go this frame ([`aim`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aim {
    /// No target: beams run their `length` along their direction.
    Free,
    /// A point in the world: `vfx.to`, or where `vfx.to_entity` is now.
    At([f32; 3]),
    /// `vfx.to_entity` names no entity in this world (deleted, or not in the world loaded), or a
    /// transient one while the instance is saved with the world (after a load its id names
    /// another): the instance's beams are dropped, its other emitters play on.
    Lost(u64),
}

/// Where `holder`'s instance aims its beams. A target is held as the entity's id, as parents and
/// joints are: ids are kept by a save and a load (and so by a world replaced wholesale with a
/// saved one) and never handed out again in a world, and an undone delete brings the same id
/// back, so the beam finds its target again. Transient ids restart with each world, hence
/// [`Aim::Lost`] for a saved instance aiming at one.
pub fn aim(world: &World, holder: &crate::world::Entity, spec: &VfxSpec) -> Aim {
    match (spec.to, spec.to_entity) {
        (Some(to), _) => Aim::At(to),
        (None, Some(id)) => match world.get(id) {
            Some(t) if t.transient && !holder.transient => Aim::Lost(id),
            Some(t) => {
                let p = t.world_position();
                Aim::At([p.x, p.y, p.z])
            }
            None => Aim::Lost(id),
        },
        (None, None) => Aim::Free,
    }
}

// ---------------------------------------------------------------------------------------------
// An effect's light as it ends

/// Lives a lifetime range is sampled at (midpoints): enough that a range's average is smooth.
const LIFE_SAMPLES: usize = 8;

/// The light one particle of life `l` gives at age `s`, as a fraction of its first: falling
/// linearly to nothing at its death (particles fade out), so a burst's light never steps.
fn glow(s: f64, l: f64) -> f64 {
    if l <= 0.0 { 0.0 } else { (1.0 - s / l).clamp(0.0, 1.0) }
}

/// `∫₀ˢ glow(u, l) du`: what a stream born over the last `s` seconds gives, per unit of rate.
fn glow_integral(s: f64, l: f64) -> f64 {
    let s = s.max(0.0);
    if l <= 0.0 {
        0.0
    } else if s >= l {
        l / 2.0
    } else {
        s - s * s / (2.0 * l)
    }
}

/// Whether an emitter only keeps an effect's time with its gore left out: never evaluated,
/// drawn or lit by (`specula_effectus::GORE_KEEPER`).
pub fn unseen(m: &specula_scintilla::effect::Emitter) -> bool {
    m.name == specula_effectus::GORE_KEEPER
}

/// What a burst of `cycles` cycles `interval` apart (its first at `a0` seconds before now: `a0`
/// is the age of the first cycle's particles) gives now, per particle of a cycle, every particle
/// of life `l` fading linearly to nothing: `Σₖ glow(a0 − k·interval, l)` over the cycles born and
/// not yet dead, in closed form (any count of cycles Scintilla allows, never a loop over them).
fn burst_glow(a0: f64, interval: f64, cycles: u32, l: f64) -> f64 {
    if cycles == 0 || l <= 0.0 || a0 < 0.0 {
        return 0.0;
    }
    if interval <= 0.0 {
        return f64::from(cycles) * glow(a0, l);
    }
    // Cycle k is born when a0 − k·interval ≥ 0, and alive while a0 − k·interval < l.
    let hi = (a0 / interval).floor().min(f64::from(cycles - 1));
    let lo = (((a0 - l) / interval).floor() + 1.0).max(0.0);
    if hi < lo {
        return 0.0;
    }
    let n = hi - lo + 1.0;
    // Σ (1 − (a0 − k·i)/l) = n − (n·a0 − i·Σk)/l, Σk = n(lo + hi)/2.
    (n - (n * a0 - interval * n * (lo + hi) / 2.0) / l).max(0.0)
}

/// The light the particles give `age` seconds in, closed form: each emitter's stream and
/// bursts, every particle fading to nothing over its life (lives averaged over the emitter's
/// range), weighted by its emissive brightness (every emitter alike when none glows).
fn emitted(effect: &Effect, age: f64) -> f64 {
    let seen = || effect.emitters.iter().filter(|e| !unseen(e));
    let any_glow = seen().any(|e| e.emissive > 0.0);
    seen()
        .map(|e| {
            let w = if any_glow { f64::from(e.emissive.max(0.0)) } else { 1.0 };
            let (l0, l1) = (f64::from(e.lifetime[0].min(e.lifetime[1])), f64::from(e.lifetime[0].max(e.lifetime[1])));
            let a = age - f64::from(e.delay);
            let end = e.duration.map_or(f64::INFINITY, f64::from);
            let mut alive = 0.0;
            for i in 0..LIFE_SAMPLES {
                let l = l0 + (l1 - l0) * (i as f64 + 0.5) / LIFE_SAMPLES as f64;
                if e.rate > 0.0 && a > 0.0 {
                    alive += f64::from(e.rate) * (glow_integral(a, l) - glow_integral(a - end, l));
                }
                for b in &e.bursts {
                    alive += f64::from(b.count) * burst_glow(a - f64::from(b.time), f64::from(b.interval), b.cycles, l);
                }
            }
            w * alive / LIFE_SAMPLES as f64
        })
        .sum()
}

/// How far an effect that ends has died down, 0..1: 1 until its last particle is born, then the
/// light its remaining particles give over what they gave at that last birth (closed form,
/// [`emitted`]): it falls as they fade and die and is 0 when the last one is gone, never a step.
/// A loop that plays until removed is 1. (Before 2026-11-24 the light stayed at full until the
/// last particle died, then went out: a pop.)
pub fn light_fade(effect: &Effect, age: f64) -> f32 {
    let Some(end) = effect.finished_after() else { return 1.0 };
    let end = f64::from(end);
    // The last birth of any emitter: after it nothing new glows, so the light only falls.
    let last_birth = effect.emitters.iter().filter(|e| !unseen(e)).filter_map(|e| Some(f64::from(e.finished_after()? - e.lifetime[0].max(e.lifetime[1])))).fold(0.0, f64::max);
    if age <= last_birth {
        return 1.0;
    }
    if age >= end {
        return 0.0;
    }
    let at_birth = emitted(effect, last_birth);
    if at_birth <= 0.0 {
        return 0.0;
    }
    (emitted(effect, age) / at_birth).clamp(0.0, 1.0) as f32
}

/// An effect's light `age` seconds in: its own level (flicker, a flash's dimming) times how far
/// the effect has died down ([`light_fade`]). The world and the preview both draw this.
pub fn light_level(effect: &Effect, light: &specula_scintilla::effect::Light, age: f64, seed: u32) -> f32 {
    light.level(age, seed) * light_fade(effect, age)
}

// ---------------------------------------------------------------------------------------------
// Photosensitivity

/// Params as bits, the seed left out (it never changes how often an effect flashes).
pub fn params_key(p: &Params) -> [u32; 9] {
    [p.rate.to_bits(), p.size.to_bits(), p.speed.to_bits(), p.alpha.to_bits(), p.intensity.to_bits(), p.tint[0].to_bits(), p.tint[1].to_bits(), p.tint[2].to_bits(), u32::from(p.light)]
}

// ---------------------------------------------------------------------------------------------
// Textures

/// A loader job: the asset path, linear (normal maps) or sRGB, and the file.
type Job = Load;
/// A loader result: the asset path, linear, the file's modification time and the image.
type Loaded = Done;

/// What the loader thread is asked: an asset PNG (its path, linear or sRGB, the file), or a
/// built-in texture generated by its function (some take seconds: never on the engine thread).
enum Load {
    Png(String, bool, PathBuf, Option<Arc<dyn crate::pack_source::AssetSource>>),
    Builtin(&'static str),
}

/// What it answers.
enum Done {
    /// Its mip levels made there too (an image of 2048 x 2048 takes a while).
    Png(String, bool, Option<SystemTime>, Result<Mipped, String>),
    /// The image's size, whether it is colour (sRGB), and its mip levels (made there too).
    Builtin(&'static str, Option<Result<BuiltinImage, String>>),
}

/// A built-in texture made on the loader thread: its size, whether it is colour (sRGB), and its
/// mip levels.
type BuiltinImage = (u32, u32, bool, Vec<Vec<u8>>);
/// The loader thread's job and result channels.
type Loader = (Sender<Job>, Receiver<Loaded>);

enum TexState {
    Ready(TextureId),
    /// Loading (again, when the file changed: the old texture draws meanwhile).
    Loading(Option<TextureId>),
    Failed(String),
    /// Over the asset texture budget (not retried until it is freed and asked for again).
    Refused(String),
}

/// Distinct asset textures effects and decals may hold at once (each takes a bindless slot).
pub const MAX_ASSET_TEXTURES: usize = 64;
/// GPU bytes they may take together (with mips).
pub const MAX_ASSET_BYTES: u64 = 256 << 20;

struct TexEntry {
    /// GPU bytes (asset textures, with mips).
    bytes: u64,
    state: TexState,
    /// The file's modification time when it was read (asset PNGs).
    stamp: Option<SystemTime>,
    /// [`Textures::scans`] when it was last asked for (or named by the world).
    used: u64,
}

/// Asset textures neither drawn nor named by the world for this many scans (about a second
/// apart) are freed: a texture a world effect or decal names is never freed.
const EVICT_AFTER: u64 = 10;
/// How often window frames look for changed asset PNGs (captures always look first).
const RESCAN: std::time::Duration = std::time::Duration::from_secs(1);

/// The GPU textures effects and decals sample: built-ins made on first use (synchronously:
/// small, procedural), PNGs from the assets folder decoded on a loader thread and queued.
/// Asset PNGs are keyed with their colour space (normal maps are linear), reloaded when the file
/// changes (a failed one is retried), and freed when nothing has used them for a while.
pub struct Textures {
    assets: PathBuf,
    asset_source: Option<Arc<dyn crate::pack_source::AssetSource>>,
    /// Keyed by the file's canonical path under the assets folder (so `FX/a.png` and `fx/A.png`
    /// naming one file on Windows share one texture) and the colour space.
    entries: BTreeMap<(TextureRef, bool), TexEntry>,
    /// Asset paths as written → their canonical key (cleared each scan).
    aliases: BTreeMap<String, String>,
    loader: Option<Loader>,
    scans: u64,
    scanned: Option<std::time::Instant>,
}

impl Textures {
    fn new(assets: &Path) -> Textures {
        Textures { assets: assets.to_path_buf(), asset_source: None, entries: BTreeMap::new(), aliases: BTreeMap::new(), loader: None, scans: 0, scanned: None }
    }

    pub fn set_asset_source(&mut self, source: Option<Arc<dyn crate::pack_source::AssetSource>>) {
        self.asset_source = source;
    }

    /// The colour texture, if it is ready; asset PNGs start loading on first ask.
    pub fn get(&mut self, gpu: &mut Gpu, r: &TextureRef) -> Option<TextureId> {
        self.get_as(gpu, r, false)
    }

    /// A normal map (linear data, never sRGB-decoded), if it is ready.
    pub fn get_linear(&mut self, gpu: &mut Gpu, r: &TextureRef) -> Option<TextureId> {
        self.get_as(gpu, r, true)
    }

    /// The canonical key of an asset path: the file's real path under the assets folder ('/'
    /// separators; case-folded on Windows, whose file names ignore case).
    fn canon(&mut self, path: &str) -> String {
        if let Some(c) = self.aliases.get(path) {
            return c.clone();
        }
        let fold = |s: String| if cfg!(windows) { s.to_lowercase() } else { s };
        let real = std::fs::canonicalize(self.assets.join(path))
            .ok()
            .and_then(|f| std::fs::canonicalize(&self.assets).ok().and_then(|a| f.strip_prefix(a).ok().map(|r| r.to_string_lossy().replace('\\', "/"))));
        let c = fold(real.unwrap_or_else(|| path.to_owned()));
        if self.aliases.len() >= 4 * MAX_ASSET_TEXTURES {
            self.aliases.clear();
        }
        self.aliases.insert(path.to_owned(), c.clone());
        c
    }

    fn key(&mut self, r: &TextureRef, linear: bool) -> (TextureRef, bool) {
        match r {
            // Built-ins carry their own colour space.
            TextureRef::Builtin(_) => (r.clone(), false),
            TextureRef::Asset(p) => (TextureRef::Asset(self.canon(p)), linear),
        }
    }

    /// [`Textures::key`] without resolving a path not seen yet.
    fn key_ref(&self, r: &TextureRef, linear: bool) -> (TextureRef, bool) {
        match r {
            TextureRef::Builtin(_) => (r.clone(), false),
            TextureRef::Asset(p) => (TextureRef::Asset(self.aliases.get(p).cloned().unwrap_or_else(|| p.clone())), linear),
        }
    }

    /// Whether another asset texture of `bytes` fits the budget (`None`: just counting).
    fn admit(&self, except: &(TextureRef, bool), bytes: Option<u64>) -> Result<(), String> {
        let live = self.entries.iter().filter(|(k, e)| *k != except && matches!(k.0, TextureRef::Asset(_)) && matches!(e.state, TexState::Ready(_) | TexState::Loading(_)));
        let (count, used) = live.fold((0usize, 0u64), |(n, b), (_, e)| (n + 1, b + e.bytes));
        if count >= MAX_ASSET_TEXTURES {
            return Err(format!("texture_budget: {} distinct asset textures are loaded (at most {MAX_ASSET_TEXTURES}); reuse textures or free some", count));
        }
        if let Some(b) = bytes {
            if used + b > MAX_ASSET_BYTES {
                return Err(format!("texture_budget: {} MiB of asset textures with this one (at most {} MiB); use smaller PNGs", (used + b) >> 20, MAX_ASSET_BYTES >> 20));
            }
        }
        Ok(())
    }

    fn get_as(&mut self, gpu: &mut Gpu, r: &TextureRef, linear: bool) -> Option<TextureId> {
        let frame = self.scans;
        let key = self.key(r, linear);
        if let Some(e) = self.entries.get_mut(&key) {
            e.used = frame;
            return match e.state {
                TexState::Ready(id) | TexState::Loading(Some(id)) => Some(id),
                _ => None,
            };
        }
        let _ = gpu;
        match r {
            TextureRef::Builtin(name) => {
                // Generated on the loader thread (a texture function can take seconds: never on
                // the engine thread); until it is back what uses it is not drawn, the frame says
                // so, and a capture waits for it (`pending`).
                let state = if self.loader().0.send(Load::Builtin(name)).is_ok() { TexState::Loading(None) } else { TexState::Failed(format!("texture {name}: the loader thread is not running")) };
                self.entries.insert(key, TexEntry { bytes: 0, state, stamp: None, used: frame });
                None
            }
            TextureRef::Asset(_) => {
                let TextureRef::Asset(path) = &key.0 else { return None };
                let state = match self.admit(&key, None) {
                    Ok(()) => self.send(&path.clone(), linear),
                    Err(m) => TexState::Refused(format!("texture {}: {m}", r.name())),
                };
                self.entries.insert(key, TexEntry { bytes: 0, state, stamp: None, used: frame });
                None
            }
        }
    }

    fn send(&mut self, path: &str, linear: bool) -> TexState {
        let file = self.assets.join(path);
        let source = self.asset_source.clone();
        if self.loader().0.send(Load::Png(path.to_string(), linear, file, source)).is_ok() {
            TexState::Loading(None)
        } else {
            TexState::Failed(format!("texture {path}: the loader thread is not running"))
        }
    }

    /// The texture now, loading an asset PNG on this thread if it isn't ready (tool previews:
    /// the same call gives the same images, whatever the loader thread is doing).
    pub fn ensure(&mut self, gpu: &mut Gpu, r: &TextureRef) -> Option<TextureId> {
        if !matches!(r, TextureRef::Asset(_)) {
            return self.get(gpu, r);
        }
        let key = self.key(r, false);
        let TextureRef::Asset(path) = key.0.clone() else { return None };
        let path = path.as_str();
        let stamp = if self.asset_source.is_some() { None } else { file_stamp(&self.assets.join(path)) };
        if let Some(e) = self.entries.get_mut(&key) {
            e.used = self.scans;
            if let TexState::Ready(id) = e.state {
                if self.asset_source.is_some() || e.stamp == stamp {
                    return Some(id);
                }
            }
        }
        let (stamp, loaded) = read_png(path, &self.assets.join(path), self.asset_source.as_deref());
        let loaded = loaded.and_then(|img| mip(img, false)).and_then(|m| self.admit(&key, Some(texture_bytes(&m))).map(|()| m));
        let state = upload(gpu, path, false, stamp, loaded, true);
        let id = match state.0 {
            TexState::Ready(id) => Some(id),
            _ => None,
        };
        self.replace(gpu, key, state);
        id
    }

    /// Puts a load's result in place, freeing the texture it replaces.
    fn replace(&mut self, gpu: &mut Gpu, key: (TextureRef, bool), (state, stamp, bytes): (TexState, Option<SystemTime>, u64)) {
        let used = self.entries.get(&key).map_or(self.scans, |e| e.used);
        let old = self.entries.insert(key, TexEntry { bytes, state, stamp, used });
        if let Some(TexEntry { state: TexState::Ready(id) | TexState::Loading(Some(id)), .. }) = old {
            gpu.destroy_texture(id);
        }
    }

    fn loader(&mut self) -> &Loader {
        self.loader.get_or_insert_with(|| {
            let (job_tx, job_rx) = std::sync::mpsc::channel::<Job>();
            let (done_tx, done_rx) = std::sync::mpsc::channel();
            let spawned = std::thread::Builder::new().name("specula-vfx-loader".into()).spawn(move || {
                for job in job_rx {
                    let done = match job {
                        Load::Png(key, linear, file, source) => {
                            let (stamp, result) = read_png(&key, &file, source.as_deref());
                            Done::Png(key, linear, stamp, result.and_then(|img| mip(img, linear)))
                        }
                        // The one place a built-in texture's function runs (this thread).
                        Load::Builtin(name) => Done::Builtin(
                            name,
                            builtin_textures::builtin(name).map(|img| {
                                let format = if img.srgb { TextureFormat::Rgba8Srgb } else { TextureFormat::Rgba8Unorm };
                                specula_gpu::generate_mips(img.width, img.height, format, &img.pixels).map(|l| (img.width, img.height, img.srgb, l)).map_err(|e| e.to_string())
                            }),
                        ),
                    };
                    if done_tx.send(done).is_err() {
                        break;
                    }
                }
            });
            if let Err(e) = spawned {
                eprintln!("specula: vfx loader thread: {e}");
            }
            (job_tx, done_rx)
        })
    }

    /// Uploads finished loads (queued: never waits for the GPU). Returns whether a scan is due
    /// (`fresh`: now; else at most every second): the caller marks what the world names
    /// ([`Textures::touch`]), then calls [`Textures::rescan`].
    pub fn pump(&mut self, gpu: &mut Gpu, fresh: bool) -> bool {
        if let Some((_, rx)) = &self.loader {
            let done: Vec<Loaded> = rx.try_iter().collect();
            for d in done {
                let (path, linear, stamp, result) = match d {
                    Done::Png(path, linear, stamp, result) => (path, linear, stamp, result),
                    Done::Builtin(name, img) => {
                        let key = (TextureRef::Builtin(name), false);
                        let state = match img {
                            None => TexState::Failed(format!("no built-in texture '{name}'")),
                            Some(Err(e)) => TexState::Failed(format!("texture {name}: {e}")),
                            Some(Ok((w, h, srgb, levels))) => {
                                let format = if srgb { TextureFormat::Rgba8Srgb } else { TextureFormat::Rgba8Unorm };
                                let refs: Vec<&[u8]> = levels.iter().map(Vec::as_slice).collect();
                                // Queued (never waits for the GPU), as an asset PNG's upload.
                                match gpu.queue_texture_levels(w, h, format, &refs, sampler()) {
                                    Ok(id) => TexState::Ready(id),
                                    Err(e) => TexState::Failed(format!("texture {name}: {e}")),
                                }
                            }
                        };
                        self.replace(gpu, key, (state, None, 0));
                        continue;
                    }
                };
                let key = (TextureRef::Asset(path), linear);
                // A synchronous load (`ensure`) may have got there first.
                if !matches!(self.entries.get(&key), Some(TexEntry { state: TexState::Loading(_), .. })) {
                    continue;
                }
                let result = result.and_then(|img| self.admit(&key, Some(texture_bytes(&img))).map(|()| img));
                let state = upload(gpu, key.0.name(), linear, stamp, result, false);
                self.replace(gpu, key, state);
            }
        }
        let due = fresh || self.scanned.is_none_or(|t| t.elapsed() >= RESCAN);
        if due {
            self.scanned = Some(std::time::Instant::now());
        }
        due
    }

    /// Marks a texture the world names as in use (it is never freed).
    pub fn touch(&mut self, r: &TextureRef, linear: bool) {
        let scans = self.scans;
        let key = self.key(r, linear);
        if let Some(e) = self.entries.get_mut(&key) {
            e.used = scans;
        }
    }

    /// Reloads changed asset PNGs and frees the ones nothing has used for a while.
    pub fn rescan(&mut self, gpu: &mut Gpu) {
        self.scans += 1;
        // Paths are resolved again (a file may have appeared, or been renamed).
        self.aliases.clear();
        let frame = self.scans;
        let stale: Vec<(TextureRef, bool)> = self
            .entries
            .iter()
            .filter(|((r, _), e)| matches!(r, TextureRef::Asset(_)) && frame.saturating_sub(e.used) > EVICT_AFTER)
            .map(|(k, _)| k.clone())
            .collect();
        for key in stale {
            if let Some(TexEntry { state: TexState::Ready(id) | TexState::Loading(Some(id)), .. }) = self.entries.remove(&key) {
                gpu.destroy_texture(id);
            }
        }
        let changed: Vec<(TextureRef, bool)> = if self.asset_source.is_some() {
            Vec::new()
        } else {
            self.entries
                .iter()
                .filter(|(_, e)| !matches!(e.state, TexState::Loading(_) | TexState::Refused(_)))
                .filter_map(|((r, linear), e)| match r {
                    TextureRef::Asset(path) => (file_stamp(&self.assets.join(path)) != e.stamp).then(|| (r.clone(), *linear)),
                    TextureRef::Builtin(_) => None,
                })
                .collect()
        };
        // Refused for the budget: tried again once there is room.
        let refused: Vec<(TextureRef, bool)> = self.entries.iter().filter(|(_, e)| matches!(e.state, TexState::Refused(_))).map(|(k, _)| k.clone()).collect();
        for key in refused {
            if self.admit(&key, None).is_ok() {
                if let TextureRef::Asset(path) = &key.0 {
                    let state = self.send(&path.clone(), key.1);
                    if let Some(e) = self.entries.get_mut(&key) {
                        e.state = state;
                    }
                }
            }
        }
        for key in changed {
            let TextureRef::Asset(path) = &key.0 else { continue };
            let path = path.clone();
            let state = self.send(&path, key.1);
            if let Some(e) = self.entries.get_mut(&key) {
                e.state = match (std::mem::replace(&mut e.state, TexState::Failed(String::new())), state) {
                    (TexState::Ready(old), TexState::Loading(None)) => TexState::Loading(Some(old)),
                    (_, s) => s,
                };
            }
        }
    }

    /// Whether a texture is still being loaded or generated (asked for, not ready, not failed).
    pub fn loading(&self, r: &TextureRef) -> bool {
        matches!(self.entries.get(&self.key_ref(r, false)).map(|e| &e.state), Some(TexState::Loading(None)))
    }

    /// Whether a texture is not ready yet: still loading or being generated, or never asked for.
    pub fn waiting_for(&self, r: &TextureRef) -> bool {
        matches!(self.entries.get(&self.key_ref(r, false)).map(|e| &e.state), None | Some(TexState::Loading(None)))
    }

    /// Textures still loading or being generated.
    pub fn pending(&self) -> usize {
        self.entries.values().filter(|e| matches!(e.state, TexState::Loading(_))).count()
    }

    /// Why a texture isn't drawn (loading or failed), if it isn't.
    fn problem(&self, r: &TextureRef) -> Option<String> {
        let mut m = String::new();
        self.write_problem(r, &mut m).then_some(m)
    }

    /// Writes why a texture isn't drawn (`false`: it is, or isn't known).
    fn write_problem(&self, r: &TextureRef, out: &mut String) -> bool {
        use std::fmt::Write;
        match self.entries.get(&self.key_ref(r, false)).map(|e| &e.state) {
            None => {
                let _ = write!(out, "texture {}: unavailable", r.name());
            }
            Some(TexState::Ready(_) | TexState::Loading(Some(_))) => return false,
            Some(TexState::Loading(None)) => {
                let _ = write!(out, "texture {}: still loading", r.name());
            }
            Some(TexState::Failed(m) | TexState::Refused(m)) => out.push_str(m),
        }
        true
    }

    pub fn loaded(&self) -> usize {
        self.entries.values().filter(|e| matches!(e.state, TexState::Ready(_))).count()
    }
}

/// GPU bytes of an image with its mips.
fn texture_bytes(img: &Mipped) -> u64 {
    u64::from(img.0) * u64::from(img.1) * 4 * 4 / 3
}

/// A texture's size and its mip levels.
type Mipped = (u32, u32, Vec<Vec<u8>>);

/// A decoded PNG's mip levels (made on the loader thread, never the engine's: an image of 2048 x
/// 2048 takes a while).
fn mip(img: specula_core::png::Image, linear: bool) -> Result<Mipped, String> {
    let format = if linear { TextureFormat::Rgba8Unorm } else { TextureFormat::Rgba8Srgb };
    let (w, h) = (img.width, img.height);
    specula_gpu::generate_mips_owned(w, h, format, img.rgba).map(|l| (w, h, l)).map_err(|e| e.to_string())
}

/// A decoded PNG uploaded (`now`: synchronously, else queued), with its file time and bytes.
fn upload(gpu: &mut Gpu, key: &str, linear: bool, stamp: Option<SystemTime>, loaded: Result<Mipped, String>, now: bool) -> (TexState, Option<SystemTime>, u64) {
    let format = if linear { TextureFormat::Rgba8Unorm } else { TextureFormat::Rgba8Srgb };
    match loaded {
        Err(m) if m.starts_with("texture_budget") => (TexState::Refused(format!("texture {key}: {m}")), stamp, 0),
        Err(m) => (TexState::Failed(m), stamp, 0),
        Ok(img) => {
            let bytes = texture_bytes(&img);
            let (w, h, l) = &img;
            let refs: Vec<&[u8]> = l.iter().map(Vec::as_slice).collect();
            let id = if now { gpu.upload_texture_levels(*w, *h, format, &refs, sampler()) } else { gpu.queue_texture_levels(*w, *h, format, &refs, sampler()) };
            match id {
                Ok(id) => (TexState::Ready(id), stamp, bytes),
                Err(e) => (TexState::Failed(format!("texture {key}: {e}")), stamp, 0),
            }
        }
    }
}

fn file_stamp(file: &Path) -> Option<SystemTime> {
    std::fs::metadata(file).and_then(|m| m.modified()).ok()
}

/// Trilinear, clamped (particles and decals never wrap).
fn sampler() -> TextureSampler {
    TextureSampler { wrap_u: TextureWrap::ClampToEdge, wrap_v: TextureWrap::ClampToEdge, ..TextureSampler::default() }
}

/// The file's modification time (read first: a change after it is seen next scan) and its image.
fn read_png(key: &str, file: &Path, source: Option<&dyn crate::pack_source::AssetSource>) -> (Option<SystemTime>, Result<specula_core::png::Image, String>) {
    if let Some(src) = source {
        let res = crate::pack_source::read_bytes_compat(src, key)
            .ok_or_else(|| format!("texture {key}: not found in mounted .spak archive"))
            .and_then(|bytes| decode_png_bytes(key, &bytes));
        return (None, res);
    }
    (file_stamp(file), decode_png(key, file))
}

fn decode_png_bytes(key: &str, bytes: &[u8]) -> Result<specula_core::png::Image, String> {
    if bytes.len() < 24 || bytes[..8] != *b"\x89PNG\r\n\x1a\n" {
        return Err(format!("texture {key}: not a PNG"));
    }
    let (w, h) = (u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]), u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]));
    if w > MAX_ASSET_TEXTURE_SIDE || h > MAX_ASSET_TEXTURE_SIDE {
        return Err(format!("texture {key}: {w}x{h} pixels; effect textures may be at most {MAX_ASSET_TEXTURE_SIDE} per side"));
    }
    specula_core::png::decode(bytes).map_err(|e| format!("texture {key}: not a readable PNG ({e:?})"))
}

pub(crate) fn decode_png(key: &str, file: &Path) -> Result<specula_core::png::Image, String> {
    let bytes = std::fs::read(file).map_err(|e| format!("texture {key}: {e}"))?;
    decode_png_bytes(key, &bytes)
}

/// The grid a texture is laid out in when an emitter gives no flipbook (built-in sheets).
fn natural_grid(r: &TextureRef) -> [u32; 2] {
    match r {
        TextureRef::Builtin("smoke" | "flame") => [4, 4],
        _ => [1, 1],
    }
}

// ---------------------------------------------------------------------------------------------
// Frames

/// The view a frame's effects are built for.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub view_proj: Mat4,
    pub eye: Vec3,
    /// Unit view direction.
    pub forward: Vec3,
    /// Orthographic height in metres (`None`: perspective with `fov_y_deg`).
    pub ortho: Option<f32>,
    pub fov_y_deg: f32,
    pub width: u32,
    pub height: u32,
}

impl View {
    pub fn of(camera: &crate::sight::Camera, width: u32, height: u32) -> View {
        let ortho = match camera.projection {
            crate::sight::Projection::Ortho { height_m } => Some(height_m),
            crate::sight::Projection::Perspective => None,
        };
        View {
            view_proj: camera.view_proj(width, height),
            eye: camera.eye,
            forward: (camera.target - camera.eye).normalize(),
            ortho,
            fov_y_deg: camera.fov_y_deg,
            width: width.max(1),
            height: height.max(1),
        }
    }

    /// Pixels per metre at `distance` metres (the fill cap's own measure, [`Self::sight`]).
    pub fn px_per_m(&self, distance: f32) -> f32 {
        self.sight().px_per_m(distance)
    }

    /// What the particle system's fill cap knows of this view (`specula_scintilla::rarus`): the
    /// measured check thins by the same functions at its own view.
    pub fn sight(&self) -> specula_scintilla::rarus::Sight {
        let (e, f) = (self.eye, self.forward);
        specula_scintilla::rarus::Sight { eye: [e.x, e.y, e.z], forward: [f.x, f.y, f.z], ortho: self.ortho, fov_y_deg: self.fov_y_deg, width: self.width, height: self.height }
    }

    /// The distance an effect's LOD is measured at. Under a perspective view it is the distance
    /// from the eye; under an orthographic one (a 2D game's view) the eye's distance changes
    /// nothing on screen (`view_2d` puts the eye 100 m back, past every default `lod.end`, and
    /// every effect drew a quarter of its particles), so it is the distance at which a
    /// perspective view of the same `fov_y_deg` draws a metre as large as this view does.
    pub fn lod_distance(&self, distance: f32) -> f32 {
        match self.ortho {
            Some(h) => h.max(1e-3) * 0.5 / (self.fov_y_deg.to_radians() * 0.5).tan().max(1e-3),
            None => distance,
        }
    }

    /// Whether any of the box can be in view (conservative).
    pub fn sees(&self, lo: Vec3, hi: Vec3) -> bool {
        let clip: [Vec4; 8] = std::array::from_fn(|i| {
            let p = Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z });
            self.view_proj.mul_vec4(p.extend(1.0))
        });
        let all = |f: &dyn Fn(&Vec4) -> bool| clip.iter().all(f);
        !(all(&|p| p.w <= 0.0) || all(&|p| p.x < -p.w) || all(&|p| p.x > p.w) || all(&|p| p.y < -p.w) || all(&|p| p.y > p.w))
    }

    /// The pixel rectangle `[x, y, w, h]` of a box (clipped to the image), if any of it is in front.
    pub fn screen_rect(&self, lo: Vec3, hi: Vec3) -> Option<[u32; 4]> {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let mut any = false;
        for i in 0..8 {
            let p = Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z });
            let c = self.view_proj.mul_vec4(p.extend(1.0));
            if c.w <= 1e-4 {
                // A corner behind the eye: the box may reach any edge.
                (x0, y0, x1, y1) = (0.0, 0.0, self.width as f32, self.height as f32);
                any = true;
                break;
            }
            let (sx, sy) = ((c.x / c.w * 0.5 + 0.5) * self.width as f32, (c.y / c.w * 0.5 + 0.5) * self.height as f32);
            (x0, y0, x1, y1) = (x0.min(sx), y0.min(sy), x1.max(sx), y1.max(sy));
            any = true;
        }
        if !any {
            return None;
        }
        let (w, h) = (self.width as f32, self.height as f32);
        let (x0, y0, x1, y1) = (x0.clamp(0.0, w), y0.clamp(0.0, h), x1.clamp(0.0, w), y1.clamp(0.0, h));
        (x1 > x0 && y1 > y0).then(|| [x0 as u32, y0 as u32, (x1 - x0).ceil() as u32, (y1 - y0).ceil() as u32])
    }
}

/// A frame's effects, owned by the caller while the frame renders (see [`Vfx::take_frame`]).
#[derive(Default)]
pub struct Frame {
    pub particles: Vec<specula_gpu::Particle>,
    pub materials: Vec<specula_gpu::ParticleMaterial>,
    pub decals: Vec<specula_gpu::Decal>,
}

impl Frame {
    pub fn effects(&self) -> specula_gpu::Effects<'_> {
        specula_gpu::Effects { particles: &self.particles, materials: &self.materials, decals: &self.decals }
    }

    fn clear(&mut self) {
        self.particles.clear();
        self.materials.clear();
        self.decals.clear();
    }
}

/// One effect instance drawn this frame (for sight packets and `vfx_info`).
#[derive(Clone, Copy, Debug)]
pub struct Shown {
    pub entity: u64,
    /// Particles drawn and alive (before thinning).
    pub drawn: u32,
    pub live: u32,
    /// Box of the drawn particles (`None`: none drawn).
    pub bounds: Option<(Vec3, Vec3)>,
    /// Estimated screen pixels its particles cover.
    pub fill_px: f32,
}

/// One decal drawn this frame.
#[derive(Clone, Copy, Debug)]
pub struct ShownDecal {
    pub entity: u64,
    pub lo: Vec3,
    pub hi: Vec3,
}

/// What a frame's effects did.
#[derive(Default)]
pub struct Report {
    /// Instances with a `vfx` in the frame (shown, on its layer), and how many were drawn.
    pub instances: u32,
    pub culled: u32,
    pub finished: u32,
    pub emitters: u32,
    pub emitters_over_cap: u32,
    pub expected: f32,
    pub stats: EvalStats,
    pub fill_px: f32,
    pub fill_px_before_cap: f32,
    pub fill_cap_px: f32,
    pub screen_px: f32,
    pub over_particles: bool,
    pub over_fill: bool,
    /// Instances in view not drawn this frame (composition or textures not back, past the
    /// limit, or not composing), and of them those whose composition is still on a worker: a
    /// capture that gave up waiting says so with these.
    pub not_drawn: u32,
    pub composing: u32,
    /// Instances drawn whose composition flashes by the analytic rule (reported, not a gate).
    pub rule_flashing: u32,
    /// Expected CPU work after the budget, and whether the work budget cut something.
    pub work_expected: f32,
    pub over_work: bool,
    /// Particles the fill cap removed after evaluation (what the estimate missed).
    pub fill_thinned: u32,
    pub decals: u32,
    pub decals_skipped: u32,
    /// Screen area the drawn decals' boxes cover, in screens.
    pub decal_fill: f32,
    pub lights: u32,
    pub lights_dropped: u32,
    pub cpu_ms: f64,
    pub problems: Vec<String>,
    pub shown: Vec<Shown>,
    pub shown_decals: Vec<ShownDecal>,
    /// The frame's time and view (packets project with it).
    pub time_s: f64,
    /// Last frame's problems (a problem that persists reuses its string) and a reused buffer.
    prev: Vec<String>,
    buf: String,
}

impl Report {
    fn reset(&mut self) {
        let (mut problems, mut shown, mut decals) = (std::mem::take(&mut self.problems), std::mem::take(&mut self.shown), std::mem::take(&mut self.shown_decals));
        let (mut prev, buf) = (std::mem::take(&mut self.prev), std::mem::take(&mut self.buf));
        prev.clear();
        std::mem::swap(&mut prev, &mut problems);
        shown.clear();
        decals.clear();
        *self = Report { problems, shown, shown_decals: decals, prev, buf, ..Report::default() };
    }

    /// Notes a problem written by `m` (no allocation while the same problem persists).
    fn problem(&mut self, m: impl FnOnce(&mut String)) {
        if self.problems.len() >= MAX_PROBLEMS {
            return;
        }
        self.buf.clear();
        m(&mut self.buf);
        if self.problems.contains(&self.buf) {
            return;
        }
        let kept = match self.prev.iter().position(|p| *p == self.buf) {
            Some(i) => self.prev.swap_remove(i),
            None => self.buf.clone(),
        };
        self.problems.push(kept);
    }

    /// Counts for perf_frame and vfx_info.
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("instances", Json::from(self.instances)),
            ("culled", Json::from(self.culled)),
            ("finished", Json::from(self.finished)),
            ("emitters", Json::from(self.emitters)),
            ("emitters_over_cap", Json::from(self.emitters_over_cap)),
            ("particles", Json::obj([
                ("expected", Json::from(self.expected.round())),
                ("live", Json::from(self.stats.live)),
                ("drawn", Json::from(self.stats.drawn)),
                ("thinned", Json::from(self.stats.thinned)),
                ("dropped", Json::from(self.stats.dropped)),
                ("killed", Json::from(self.stats.killed)),
                ("offscreen", Json::from(self.stats.offscreen)),
                ("fill_thinned", Json::from(self.fill_thinned)),
            ])),
            ("not_drawn", Json::from(self.not_drawn)),
            ("composing", Json::from(self.composing)),
            ("rule_flashing", Json::from(self.rule_flashing)),
            ("work", Json::obj([("expected", Json::from(self.work_expected.round())), ("done", Json::from(self.stats.work)), ("over", Json::from(self.over_work))])),
            ("fill_screens", Json::from(round3(self.fill_px / self.screen_px.max(1.0)))),
            ("fill_px", Json::from(self.fill_px.round())),
            ("fill_cap_px", Json::from(self.fill_cap_px.round())),
            ("over_particles", Json::from(self.over_particles)),
            ("over_fill", Json::from(self.over_fill)),
            ("decals", Json::from(self.decals)),
            ("decals_skipped", Json::from(self.decals_skipped)),
            ("decal_fill_screens", Json::from(round3(self.decal_fill))),
            ("lights", Json::from(self.lights)),
            ("lights_dropped", Json::from(self.lights_dropped)),
            ("cpu_ms", Json::from(round3(self.cpu_ms as f32))),
            ("time_s", Json::from((self.time_s * 1000.0).round() / 1000.0)),
            ("problems", Json::arr(self.problems.iter().map(|p| Json::from(p.as_str())))),
        ])
    }
}

fn round3(v: f32) -> f64 {
    (f64::from(v) * 1000.0).round() / 1000.0
}

/// The anim ground grid as effects' collision ground.
struct GroundOf<'a>(&'a crate::anim::GroundGrid);

impl eval::Ground for GroundOf<'_> {
    fn height(&self, x: f32, z: f32, y: f32) -> Option<f32> {
        specula_anim::ik::Ground::height(self.0, x, z, y + 0.5, 50.0)
    }
}

/// One visible instance while a frame is built.
#[derive(Clone)]
struct Pending {
    entity: u64,
    effect: Arc<Effect>,
    params: specula_scintilla::Params,
    start: f64,
    seed: u32,
    placement: Placement,
    distance: f32,
    /// First candidate (emitter) of this instance in the frame's candidate list.
    first: usize,
    /// Where its beams go (`vfx.to`, or `vfx.to_entity`'s position now).
    target: Option<[f32; 3]>,
    /// It has beams: its particles cover their stretch too (see [`quad_px`]).
    long: bool,
}

/// Reused per-frame scratch.
#[derive(Default)]
struct Scratch {
    pending: Vec<Pending>,
    cands: Vec<Candidate>,
    shares: Vec<Share>,
    /// The budget's own scratch, and whether each candidate is counted at all (a beam whose
    /// target is lost, the gore keeper: not).
    budget: specula_scintilla::budget::Scratch,
    counted: Vec<bool>,
    plans: Vec<EmitterPlan>,
    expected: Vec<f32>,
    cpu: Vec<eval::Particle>,
    /// Each shown instance's particles in `cpu`, and its distance.
    ranges: Vec<(usize, usize)>,
    pending_distance: Vec<f32>,
    /// Each shown instance has beams (see [`quad_px`]).
    pending_long: Vec<bool>,
    /// `(rank, pixels)` of every evaluated particle when the fill cap cuts after evaluation.
    fill_cut: Vec<(f32, f32)>,
    keys: Vec<u64>,
    /// `(distance, order, entity, decal, box lo, box hi, screen area in screens)`.
    decals: Vec<(f32, i32, u64, specula_gpu::Decal, Vec3, Vec3, f32)>,
    by_distance: Vec<(f32, u64)>,
    lights: Vec<(f32, PointLight)>,
    material_keys: Vec<(Option<TextureId>, [u32; 2], u32, bool)>,
}

/// The engine's effects: library, budgets, tracks, textures and the last frames' reports.
pub struct Vfx {
    /// `--vfx off` turns every effect and decal off (the simulation is the same either way).
    pub enabled: bool,
    pub budget: Budget,
    pub library: Library,
    pub textures: Textures,
    /// World-space emitters' tracks by entity, with the tick they were last recorded at.
    tracks: BTreeMap<u64, (Track, u64)>,
    ticks: u64,
    scratch: Scratch,
    frame: Frame,
    /// The last window frame's and the last capture's reports.
    pub window: Report,
    pub capture: Report,
}

impl Vfx {
    pub fn new(assets: &Path) -> Vfx {
        Vfx {
            enabled: true,
            budget: Budget::defaults("integrated"),
            library: {
                let l = Library::default();
                l.published.set_assets(assets);
                l
            },
            textures: Textures::new(assets),
            tracks: BTreeMap::new(),
            ticks: 0,
            scratch: Scratch::default(),
            frame: Frame::default(),
            window: Report::default(),
            capture: Report::default(),
        }
    }

    pub fn set_asset_source(&mut self, source: Option<Arc<dyn crate::pack_source::AssetSource>>) {
        self.textures.set_asset_source(source);
    }

    /// The frame buffers, for the renderer to borrow while it renders (hand them back with
    /// [`Vfx::put_frame`]).
    pub fn take_frame(&mut self) -> Frame {
        std::mem::take(&mut self.frame)
    }

    pub fn put_frame(&mut self, frame: Frame) {
        self.frame = frame;
    }

    /// Records where world-space emitters are, once per simulation tick (`t`: world time at the
    /// tick's end). Their tracks place trails that repeat exactly on a stepped clock.
    ///
    /// **From an instance's first tick, whether or not its composition is back** (an instance
    /// whose composition is not back yet may be a world-space trail): so a composition that
    /// comes late draws the whole trail, and what a picture shows never depends on when a worker
    /// returned. Each track holds at most [`Track::CAPACITY`] samples; it is dropped as soon as a
    /// composition says the effect keeps nothing where it was born.
    pub fn tick(&mut self, world: &World, generation: u64, t: f64) {
        if !self.enabled {
            return;
        }
        self.library.refresh(world, generation);
        self.ticks += 1;
        let now = self.ticks;
        let library = &self.library;
        let mut kept = 0usize;
        for e in world.fx_entities() {
            let Some(spec) = &e.vfx else { continue };
            if library.world_space_of(e.id, spec) == Some(false) {
                continue;
            }
            kept += 1;
            let p = e.world_position();
            let track = self.tracks.entry(e.id).or_insert_with(|| (Track::new(), now));
            track.0.push(t, [p.x, p.y, p.z]);
            track.1 = now;
        }
        if self.tracks.len() > kept {
            self.tracks.retain(|_, (_, at)| *at == now);
        }
    }

    /// An instance's track (tests compare them).
    #[cfg(test)]
    pub(crate) fn track(&self, id: u64) -> Option<&Track> {
        self.tracks.get(&id).map(|t| &t.0)
    }

    /// Starts loading every texture the world's effects and decals use (finished ones upload).
    /// `fresh`: look for changed asset PNGs now (a capture's first check).
    pub fn request_textures(&mut self, gpu: &mut Gpu, world: &World, fresh: bool) {
        self.pump_textures(gpu, world, fresh);
        for e in world.fx_entities() {
            if let Some(effect) = e.vfx.as_ref().and_then(|v| self.library.resolve(e.id, v)) {
                for t in effect.textures() {
                    self.textures.get(gpu, t);
                }
            }
            if let Some(d) = e.vfx.as_ref().and_then(|v| self.library.composite(e.id, v)).and_then(|c| c.decal.as_ref()) {
                self.textures.get(gpu, &d.texture);
            }
            if let Some(d) = &e.decal {
                self.textures.get(gpu, &d.texture);
                if let Some(n) = &d.normal {
                    self.textures.get_linear(gpu, n);
                }
            }
        }
    }

    /// Uploads finished loads; on a scan, marks every texture the world names first, so only
    /// textures nothing names (previews, removed effects) are ever freed.
    fn pump_textures(&mut self, gpu: &mut Gpu, world: &World, fresh: bool) {
        if !self.textures.pump(gpu, fresh) {
            return;
        }
        for e in world.fx_entities() {
            if let Some(effect) = e.vfx.as_ref().and_then(|v| self.library.resolve(e.id, v)) {
                for t in effect.textures() {
                    self.textures.touch(t, false);
                }
            }
            if let Some(d) = &e.decal {
                self.textures.touch(&d.texture, false);
                if let Some(n) = &d.normal {
                    self.textures.touch(n, true);
                }
            }
        }
        self.textures.rescan(gpu);
    }

    /// Forgets every track (a world was loaded or replaced).
    pub fn reset(&mut self) {
        self.tracks.clear();
    }

    /// Builds a frame's effects into the frame buffers: particles (sorted far to near), their
    /// materials, decals, and effect lights appended to `lights`. `window`: the report goes to
    /// [`Vfx::window`], else [`Vfx::capture`].
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        &mut self,
        gpu: &mut Gpu,
        world: &World,
        generation: u64,
        ground: Option<&crate::anim::GroundGrid>,
        view: &View,
        t: f64,
        include_ui: bool,
        lights: &mut Vec<PointLight>,
        window: bool,
    ) {
        let started = std::time::Instant::now();
        let mut report = std::mem::take(if window { &mut self.window } else { &mut self.capture });
        report.reset();
        report.time_s = t;
        self.frame.clear();
        if self.enabled {
            self.library.refresh(world, generation);
            self.pump_textures(gpu, world, false);
            self.build_decals(gpu, world, view, t, include_ui, &mut report);
            self.build_particles(gpu, world, ground, view, t, include_ui, &mut report);
            self.build_lights(world, view, t, include_ui, lights, &mut report);
        }
        report.cpu_ms = started.elapsed().as_secs_f64() * 1e3;
        *(if window { &mut self.window } else { &mut self.capture }) = report;
    }

    fn build_decals(&mut self, gpu: &mut Gpu, world: &World, view: &View, t: f64, include_ui: bool, report: &mut Report) {
        let s = &mut self.scratch;
        s.decals.clear();
        // An entity's decal component, and the decal its effect's composition carries (a
        // scorch under an explosion), which lives from the effect's start.
        for (e, own) in world.fx_entities().flat_map(|e| [(e, true), (e, false)]) {
            let held;
            let mut uv = None;
            let mut composed_model = None;
            let d = if own {
                let Some(d) = &e.decal else { continue };
                d
            } else {
                // Drawn with its instance only (composed, its textures ready).
                let Some(v) = e.vfx.as_ref().filter(|v| self.library.played(e.id, v).is_ok_and(|f| !f.emitters.iter().any(|m| !unseen(m) && self.textures.waiting_for(&m.texture)))) else { continue };
                let Some((spec, cell, m)) = self.library.composed_decal(e, v) else { continue };
                uv = Some(cell);
                composed_model = Some(m);
                held = spec;
                &held
            };
            if !in_frame(e, include_ui) {
                continue;
            }
            let opacity = d.opacity_at(t);
            if opacity <= 0.0 {
                continue;
            }
            let model = match composed_model {
                Some(m) => m,
                None => e.model() * Mat4::from_trs(Vec3::ZERO, specula_core::math::Quat::IDENTITY, Vec3::new(d.size[0], d.size[1], d.size[2])),
            };
            let (lo, hi) = box_bounds(&model);
            if !view.sees(lo, hi) {
                report.decals_skipped += 1;
                continue;
            }
            let center = (lo + hi) * 0.5;
            let distance = (center - view.eye).length();
            let radius_px = (hi - lo).length() * 0.5 * view.px_per_m(distance);
            if radius_px < 1.0 {
                report.decals_skipped += 1;
                continue;
            }
            let Some(albedo) = self.textures.get(gpu, &d.texture) else {
                let textures = &self.textures;
                report.problem(|m| {
                    textures.write_problem(&d.texture, m);
                });
                continue;
            };
            let normal = match (&d.normal, d.mode) {
                (Some(n), DecalMode::Lit) => self.textures.get_linear(gpu, n),
                _ => None,
            };
            let c = e.color;
            let gd = specula_gpu::Decal {
                model: model.to_cols_array(),
                color: [d.color[0] * c[0], d.color[1] * c[1], d.color[2] * c[2], opacity],
                albedo: Some(albedo),
                uv: uv.unwrap_or(d.uv),
                normal,
                normal_strength: d.normal_strength,
                roughness: d.roughness,
                specular: d.specular,
                emissive: d.emissive,
                mode: match d.mode {
                    DecalMode::Lit => specula_gpu::DecalMode::Lit,
                    DecalMode::Multiply => specula_gpu::DecalMode::Multiply,
                },
                angle_fade: d.angle_fade,
            };
            let screen = (view.width.max(1) * view.height.max(1)) as f32;
            let weight = if d.mode == DecalMode::Lit { 2.0 } else { 1.0 };
            let area = weight * view.screen_rect(lo, hi).map_or(0.0, |r| (r[2] * r[3]) as f32 / screen);
            s.decals.push((distance, d.order, e.id << 1 | u64::from(!own), gd, lo, hi, area));
        }
        // The nearest win: at most `max_decals`, covering at most `decal_fill_cap` screens.
        s.decals.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)));
        let (max, cap) = (self.budget.max_decals as usize, self.budget.decal_fill_cap);
        let mut fill = 0.0f32;
        let mut keep = 0;
        for d in s.decals.iter() {
            if keep == max || (keep > 0 && fill + d.6 > cap) || (keep == 0 && cap <= 0.0) {
                break;
            }
            fill += d.6;
            keep += 1;
        }
        report.decals_skipped += (s.decals.len() - keep) as u32;
        report.decal_fill = fill;
        s.decals.truncate(keep);
        s.decals.sort_unstable_by(|a, b| a.1.cmp(&b.1).then(a.2.cmp(&b.2)));
        for (_, _, id, d, lo, hi, _) in s.decals.iter() {
            self.frame.decals.push(*d);
            report.shown_decals.push(ShownDecal { entity: *id >> 1, lo: *lo, hi: *hi });
        }
        report.decals = self.frame.decals.len() as u32;
    }

    #[allow(clippy::too_many_arguments)]
    fn build_particles(&mut self, gpu: &mut Gpu, world: &World, ground: Option<&crate::anim::GroundGrid>, view: &View, t: f64, include_ui: bool, report: &mut Report) {
        // The wind as the world recorded its changes (saved and hashed with it): a function of
        // the world and the time alone, whatever frames this engine drew before.
        let wind = world.env().effects_wind();
        let s = &mut self.scratch;
        s.pending.clear();
        s.cands.clear();
        s.counted.clear();
        for e in world.fx_entities() {
            let Some(spec) = &e.vfx else { continue };
            if !in_frame(e, include_ui) {
                continue;
            }
            // Drawn once its composition is back from a worker (a world effect at once); else
            // not drawn, counted and the frame says why (a capture that gave up waiting says so).
            let effect = match self.library.played(e.id, spec) {
                Ok(effect) => effect,
                // One nowhere near the view is as good as culled (a capture never waits for it).
                Err(_) if !near_view(world, e, spec, view) => {
                    report.culled += 1;
                    continue;
                }
                Err(why) => {
                    report.not_drawn += 1;
                    report.composing += u32::from(why == NotDrawn::Composing);
                    let library = &self.library;
                    report.problem(|m| {
                        use std::fmt::Write;
                        let _ = write!(m, "entity {} '{}': ", e.id, e.name);
                        library.write_why(e.id, spec, m);
                    });
                    continue;
                }
            };
            // Every texture it draws with ready (a built-in is generated on the loader thread at
            // first use): else not drawn this frame, and said; a capture waits for them.
            let mut waiting = None;
            for m in effect.emitters.iter().filter(|m| !unseen(m)) {
                if self.textures.get(gpu, &m.texture).is_none() && self.textures.loading(&m.texture) {
                    waiting = Some(&m.texture);
                    break;
                }
            }
            if let Some(t) = waiting {
                // One nowhere near the view is as good as culled (a capture never waits for it).
                if !near_view(world, e, spec, view) {
                    report.culled += 1;
                    continue;
                }
                report.not_drawn += 1;
                let textures = &self.textures;
                report.problem(|m| {
                    textures.write_problem(t, m);
                });
                continue;
            }
            let seed = self.library.seed_of(e.id, spec);
            report.instances += 1;
            // What the analytic flash rule said of its composition where it was made: reported,
            // never a gate (the governor, stage 1c, holds a drawn frame under the limit).
            if let Some(hz) = self.library.rule_over(e.id, spec) {
                report.rule_flashing += 1;
                report.problem(|m| {
                    use std::fmt::Write;
                    let _ = write!(m, "entity {} '{}': this effect flashes by the rule: {hz:.1} a second against {}", e.id, e.name, specula_scintilla::effect::MAX_FLASH_HZ);
                });
            }
            let start = spec.start.unwrap_or(0.0);
            if effect.finished_after().is_some_and(|f| t - start > f64::from(f)) || t < start {
                report.finished += u32::from(t >= start);
                continue;
            }
            let placement = Placement::from_model(&e.model().to_cols_array());
            let track = if effect.world_space() { self.tracks.get(&e.id).map(|t| &t.0) } else { None };
            let (target, lost) = match aim(world, e, spec) {
                Aim::Free => (None, false),
                Aim::At(p) => (Some(p), false),
                Aim::Lost(id) => {
                    report.problem(|m| {
                        use std::fmt::Write;
                        let _ = write!(m, "entity {} '{}': its 'vfx.to_entity' {id} is not in this world (deleted, or transient and not saved with it); its beams are not drawn", e.id, e.name);
                    });
                    (None, true)
                }
            };
            let inst = Instance { effect, params: spec.params, seed: eval::seed_of(e.id, start, seed), start, placement, track, ground: None, target, wind };
            let (lo, hi) = eval::bounds(&inst, t);
            let (lo, hi) = (Vec3::new(lo[0], lo[1], lo[2]), Vec3::new(hi[0], hi[1], hi[2]));
            if !view.sees(lo, hi) {
                report.culled += 1;
                continue;
            }
            let center = (lo + hi) * 0.5;
            let distance = (center - view.eye).length();
            let px = view.px_per_m(distance);
            let cull_px = effect.emitters.iter().map(|m| m.cull_px).fold(f32::MAX, f32::min);
            if (hi - lo).length() * 0.5 * px < cull_px {
                report.culled += 1;
                continue;
            }
            let first = s.cands.len();
            push_candidates(&inst, e.id, distance, view, lost, t, &mut s.expected, &mut s.cands, &mut s.counted);
            let long = effect.emitters.iter().any(|m| m.beam.is_some());
            s.pending.push(Pending { entity: e.id, effect: Arc::clone(effect), params: spec.params, start, seed: inst.seed, placement, distance, first, target, long });
        }
        // The emitter cap: the nearest instances keep theirs.
        let max_emitters = self.budget.max_emitters as usize;
        if s.cands.len() > max_emitters {
            s.by_distance.clear();
            s.by_distance.extend(s.cands.iter().map(|c| (c.distance, c.key)));
            s.by_distance.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let cut = s.by_distance[max_emitters];
            for c in s.cands.iter_mut() {
                if (c.distance, c.key) >= cut {
                    c.expected = 0.0;
                    c.lod_keep = 0.0;
                    report.emitters_over_cap += 1;
                }
            }
        }
        report.emitters = s.cands.len() as u32;
        let screen = (view.width * view.height) as f32;
        report.screen_px = screen;
        report.fill_cap_px = self.budget.fill_cap * screen;
        // The fill cap's share held steady (specula_scintilla::rarus): what each instance is
        // expected to have at the moments about now, seen as now.
        let (pending, counted) = (&s.pending, &s.counted);
        let mut expected_at = |at: f64, out: &mut [f32]| expected_of_pending(pending, counted, at, out);
        let b = allocate_steady(&s.cands, self.budget.max_particles as f32, self.budget.max_work, report.fill_cap_px, t, &mut expected_at, &mut s.budget, &mut s.shares);
        report.work_expected = b.work;
        report.over_work = b.over_work;
        report.expected = b.expected;
        report.fill_px = b.fill_px;
        report.fill_px_before_cap = b.fill_px_before_cap;
        report.over_particles = b.over_particles;
        report.over_fill = b.over_fill;
        // Evaluate.
        s.cpu.clear();
        s.material_keys.clear();
        let limit = self.budget.max_particles as usize;
        let ground = ground.map(GroundOf);
        // A hard stop past twice the work budget (the budget above is an expectation).
        let max_work = (2.0 * f64::from(self.budget.max_work)).max(1.0e4) as u64;
        s.ranges.clear();
        s.pending_distance.clear();
        s.pending_long.clear();
        for p in &s.pending {
            if report.stats.work >= max_work {
                report.problem(|m| {
                    use std::fmt::Write;
                    let _ = write!(m, "effects' evaluation stopped after {max_work} work units this frame (twice [vfx] max_work: dense or costly effects)");
                });
                break;
            }
            s.plans.clear();
            for (k, m) in p.effect.emitters.iter().enumerate() {
                let share = s.shares[p.first + k];
                if share.keep <= 0.0 || unseen(m) {
                    s.plans.push(EmitterPlan { keep: 0.0, ..EmitterPlan::default() });
                    continue;
                }
                let texture = match self.textures.get(gpu, &m.texture) {
                    Some(id) => Some(id),
                    None => {
                        let textures = &self.textures;
                        report.problem(|msg| {
                            textures.write_problem(&m.texture, msg);
                        });
                        s.plans.push(EmitterPlan { keep: 0.0, ..EmitterPlan::default() });
                        continue;
                    }
                };
                let grid = m.flipbook.map_or_else(|| natural_grid(&m.texture), |f| [f.cols, f.rows]);
                let key = (texture, grid, m.soft_edge().to_bits(), m.lit);
                let material = match s.material_keys.iter().position(|k| *k == key) {
                    Some(i) => i,
                    None if s.material_keys.len() < specula_gpu::MAX_PARTICLE_MATERIALS => {
                        s.material_keys.push(key);
                        self.frame.materials.push(specula_gpu::ParticleMaterial { texture, grid, soft: m.soft_edge(), lit: m.lit });
                        s.material_keys.len() - 1
                    }
                    None => {
                        s.plans.push(EmitterPlan { keep: 0.0, ..EmitterPlan::default() });
                        continue;
                    }
                };
                s.plans.push(EmitterPlan { keep: share.keep, size_boost: share.size_boost, material: material as u16, fade_top: share.fade_top, fade_band: share.fade_band });
            }
            let track = if p.effect.world_space() { self.tracks.get(&p.entity).map(|t| &t.0) } else { None };
            let inst = Instance {
                effect: &p.effect,
                params: p.params,
                seed: p.seed,
                start: p.start,
                placement: p.placement,
                track,
                ground: ground.as_ref().map(|g| g as &dyn eval::Ground),
                target: p.target,
                wind,
            };
            let before = s.cpu.len();
            let mut st = EvalStats::default();
            eval::evaluate(&inst, t, &s.plans, limit, max_work - report.stats.work, &mut s.cpu, &mut st);
            let bounds = s.cpu[before..].iter().fold(None, |acc: Option<(Vec3, Vec3)>, q| {
                let (a, b) = particle_box(q);
                Some(acc.map_or((a, b), |(lo, hi)| (lo.min(a), hi.max(b))))
            });
            // The reach test above is conservative (a world-space trail's reach follows its
            // emitter): particles that all landed out of view aren't drawn, counted or reported.
            if bounds.is_some_and(|(lo, hi)| !view.sees(lo, hi)) {
                s.cpu.truncate(before);
                st.offscreen = st.drawn;
                st.drawn = 0;
                add_stats(&mut report.stats, &st);
                continue;
            }
            add_stats(&mut report.stats, &st);
            let drawn = &s.cpu[before..];
            let ppm = view.px_per_m(p.distance);
            let fill_px: f32 = drawn.iter().map(|q| quad_px(q, ppm, p.long, view)).sum();
            report.shown.push(Shown { entity: p.entity, drawn: st.drawn, live: st.live, bounds, fill_px });
            s.ranges.push((before, s.cpu.len()));
            s.pending_distance.push(p.distance);
            s.pending_long.push(p.long);
        }
        // The fill cap again, on what was actually evaluated (an estimate can't see a size curve
        // spiking in a burst, nor an eye inside an effect): past it, the particles of highest rank
        // are dropped (every effect alike; `specula_scintilla::rarus::fill_cut`, which the
        // measured check cuts its frames by too). Per frame: the edge can move frame to frame here
        // (the governor's case), where the expected share above is held steady.
        let fill: f32 = report.shown.iter().map(|x| x.fill_px).sum();
        report.fill_px = fill;
        if fill > report.fill_cap_px && fill > 0.0 {
            s.fill_cut.clear();
            for (i, &(a, b)) in s.ranges.iter().enumerate() {
                let ppm = view.px_per_m(s.pending_distance[i]);
                let long = s.pending_long[i];
                for j in a..b {
                    let q = &s.cpu[j];
                    s.fill_cut.push((q.rank, quad_px(q, ppm, long, view)));
                }
            }
            let cut = specula_scintilla::rarus::fill_cut(&mut s.fill_cut, report.fill_cap_px);
            let mut w = 0;
            let mut removed = 0u32;
            for (i, &(a, b)) in s.ranges.iter().enumerate() {
                let start = w;
                for j in a..b {
                    let q = s.cpu[j];
                    if q.rank < cut {
                        s.cpu[w] = q;
                        w += 1;
                    }
                }
                let kept = (w - start) as u32;
                let shown = &mut report.shown[i];
                removed += shown.drawn - kept;
                shown.fill_px *= if shown.drawn > 0 { kept as f32 / shown.drawn as f32 } else { 0.0 };
                shown.drawn = kept;
            }
            s.cpu.truncate(w);
            report.stats.drawn -= removed;
            report.stats.thinned += removed;
            report.fill_thinned = removed;
            report.over_fill = true;
            report.fill_px = report.shown.iter().map(|x| x.fill_px).sum();
        }
        // Far to near (every particle, whatever its blend: one draw, one correct order).
        s.keys.clear();
        let (eye, fwd) = (view.eye, view.forward);
        for (i, q) in s.cpu.iter().enumerate() {
            let d = (q.position[0] - eye.x) * fwd.x + (q.position[1] - eye.y) * fwd.y + (q.position[2] - eye.z) * fwd.z;
            s.keys.push(u64::from(!order_bits(d)) << 32 | i as u64);
        }
        s.keys.sort_unstable();
        for &k in &s.keys {
            let q = &s.cpu[(k & 0xffff_ffff) as usize];
            self.frame.particles.push(specula_gpu::Particle {
                position: q.position,
                size: q.size,
                color: q.color,
                rotation: q.rotation,
                stretch: q.stretch,
                additive: q.additive,
                material: q.material,
                frame: q.frame,
                facing: q.facing,
                capsule: q.capsule,
            });
        }
    }

    fn build_lights(&mut self, world: &World, view: &View, t: f64, include_ui: bool, lights: &mut Vec<PointLight>, report: &mut Report) {
        let textures = &self.textures;
        let s = &mut self.scratch;
        s.lights.clear();
        for e in world.fx_entities() {
            let Some(spec) = &e.vfx else { continue };
            if !spec.params.light || !in_frame(e, include_ui) {
                continue;
            }
            let Ok(effect) = self.library.played(e.id, spec) else { continue };
            let Some(l) = &effect.light else { continue };
            // Lit with its particles only: not while a texture they draw with is still being made.
            if effect.emitters.iter().any(|m| !unseen(m) && textures.waiting_for(&m.texture)) {
                continue;
            }
            let start = spec.start.unwrap_or(0.0);
            let age = t - start;
            let seed = self.library.seed_of(e.id, spec);
            let level = light_level(effect, l, age, eval::seed_of(e.id, start, seed));
            if level <= 0.0 {
                continue;
            }
            let model = e.model();
            let p = model.transform_point(Vec3::new(l.offset[0], l.offset[1], l.offset[2]));
            let tint = spec.params.tint;
            let light = PointLight {
                position: [p.x, p.y, p.z],
                color: [l.color[0] * tint[0], l.color[1] * tint[1], l.color[2] * tint[2]],
                intensity: l.intensity * level * spec.params.intensity,
                // Its reach follows the flame as drawn: the entity's scale and the params' size.
                range: l.range * Placement::from_model(&model.to_cols_array()).scale * spec.params.size,
            };
            // Lights near the view matter most (a light off screen can still light what's on it).
            let d = (p - view.eye).length() - light.range;
            s.lights.push((d, light));
        }
        s.lights.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.position[0].total_cmp(&b.1.position[0])).then(a.1.position[2].total_cmp(&b.1.position[2])));
        let mut added = 0;
        for (_, l) in &s.lights {
            if added < self.budget.lights && lights.len() < MAX_POINT_LIGHTS {
                lights.push(*l);
                added += 1;
            } else {
                report.lights_dropped += 1;
            }
        }
        report.lights = added;
    }

    /// The `effects` part of a sight packet for the frame just built (capture report), its
    /// screen boxes in a `width` x `height` image.
    pub fn packet_json(&self, world: &World, view: &View) -> Json {
        let r = &self.capture;
        let effects = r.shown.iter().take(MAX_PACKET_ITEMS).map(|s| {
            let e = world.get(s.entity);
            let mut f = vec![
                ("id", Json::from(s.entity)),
                ("path", Json::from(world.path_of(s.entity))),
                ("effect", Json::from(e.and_then(|e| e.vfx.as_ref()).map_or("", |v| v.effect.as_str()))),
                ("drawn", Json::from(s.drawn)),
                ("live", Json::from(s.live)),
            ];
            if let Some((lo, hi)) = s.bounds {
                f.push(("bounds", Json::obj([("min", crate::world::vec3_json(lo)), ("max", crate::world::vec3_json(hi))])));
                f.push(("screen", view.screen_rect(lo, hi).map_or(Json::Null, |r| Json::arr(r.map(Json::from)))));
            }
            f.push(("fill_px", Json::from(s.fill_px.round())));
            Json::obj(f)
        });
        let decals = r.shown_decals.iter().take(MAX_PACKET_ITEMS).map(|d| {
            let e = world.get(d.entity);
            Json::obj([
                ("id", Json::from(d.entity)),
                ("path", Json::from(world.path_of(d.entity))),
                ("texture", Json::from(e.and_then(|e| e.decal.as_ref()).map_or("", |d| d.texture.name()))),
                ("screen", view.screen_rect(d.lo, d.hi).map_or(Json::Null, |r| Json::arr(r.map(Json::from)))),
            ])
        });
        Json::obj([
            ("enabled", Json::from(self.enabled)),
            ("effects", Json::arr(effects)),
            ("effects_omitted", Json::from(r.shown.len().saturating_sub(MAX_PACKET_ITEMS))),
            ("decals", Json::arr(decals)),
            ("decals_omitted", Json::from(r.shown_decals.len().saturating_sub(MAX_PACKET_ITEMS))),
            ("frame", r.to_json()),
            ("id_buffer", Json::from("particles and decals don't write the ID buffer: subjects' visible_px and occluded are about geometry; an effect's screen box says what it covers")),
        ])
    }
}

/// What one previewed frame of an effect held.
#[derive(Clone, Debug, Default)]
pub struct PreviewFacts {
    pub stats: EvalStats,
    pub bounds: Option<(Vec3, Vec3)>,
    /// Estimated covered pixels (size² × alpha).
    pub fill_px: f32,
    pub problems: Vec<String>,
}

impl Vfx {
    /// One instance at `t` (a tool preview), into `out` sorted far to near for `view`, bounded
    /// like a window frame: thinned to `[vfx] max_particles` and `max_work`, at most `limit`
    /// particles, and a hard stop at twice the work budget.
    pub fn preview_frame(&mut self, gpu: &mut Gpu, inst: &Instance, t: f64, view: &View, limit: usize, out: &mut Frame) -> PreviewFacts {
        out.clear();
        let limit = limit.min(self.budget.max_particles as usize);
        // The frame budget, shared out evenly over the instance's emitters.
        self.scratch.expected.resize(inst.effect.emitters.len(), 0.0);
        eval::expected(inst, t, &mut self.scratch.expected);
        let want: f32 = self.scratch.expected.iter().sum();
        let work: f32 = inst.effect.emitters.iter().zip(&self.scratch.expected).map(|(m, n)| n * eval::work_per_particle(m)).sum();
        let keep = 1.0f32.min(self.budget.max_particles as f32 / want.max(1e-6)).min(self.budget.max_work / work.max(1e-6));
        // No world here: finished loads only (scans run with the world's frames).
        let _ = self.textures.pump(gpu, false);
        let mut facts = PreviewFacts::default();
        let s = &mut self.scratch;
        s.plans.clear();
        s.material_keys.clear();
        for m in &inst.effect.emitters {
            if unseen(m) {
                s.plans.push(EmitterPlan { keep: 0.0, ..EmitterPlan::default() });
                continue;
            }
            let Some(texture) = self.textures.ensure(gpu, &m.texture) else {
                facts.problems.push(self.textures.problem(&m.texture).unwrap_or_else(|| format!("texture {}: unavailable", m.texture.name())));
                s.plans.push(EmitterPlan { keep: 0.0, ..EmitterPlan::default() });
                continue;
            };
            let grid = m.flipbook.map_or_else(|| natural_grid(&m.texture), |f| [f.cols, f.rows]);
            let key = (Some(texture), grid, m.soft_edge().to_bits(), m.lit);
            let material = s.material_keys.iter().position(|k| *k == key).unwrap_or_else(|| {
                s.material_keys.push(key);
                out.materials.push(specula_gpu::ParticleMaterial { texture: Some(texture), grid, soft: m.soft_edge(), lit: m.lit });
                s.material_keys.len() - 1
            });
            s.plans.push(EmitterPlan { keep, material: material as u16, ..EmitterPlan::default() });
        }
        if keep < 1.0 {
            facts.problems.push(format!("thinned to the frame budget ([vfx] max_particles {}, max_work {}): {:.0}% of the particles drawn", self.budget.max_particles, self.budget.max_work, keep * 100.0));
        }
        s.cpu.clear();
        let max_work = (2.0 * f64::from(self.budget.max_work)).max(1.0e4) as u64;
        eval::evaluate(inst, t, &s.plans, limit, max_work, &mut s.cpu, &mut facts.stats);
        if facts.stats.work >= max_work {
            facts.problems.push(format!("evaluation stopped after {max_work} work units (twice [vfx] max_work)"));
        }
        s.keys.clear();
        let long = inst.effect.emitters.iter().any(|m| m.beam.is_some());
        for (i, q) in s.cpu.iter().enumerate() {
            let p = Vec3::new(q.position[0], q.position[1], q.position[2]);
            let (a, b) = particle_box(q);
            facts.bounds = Some(facts.bounds.map_or((a, b), |(lo, hi)| (lo.min(a), hi.max(b))));
            let d = (p - view.eye).dot(view.forward);
            let ppm = view.px_per_m(d.max(0.05));
            facts.fill_px += quad_px(q, ppm, long, view);
            s.keys.push(u64::from(!order_bits(d)) << 32 | i as u64);
        }
        s.keys.sort_unstable();
        for &k in &s.keys {
            let q = &s.cpu[(k & 0xffff_ffff) as usize];
            out.particles.push(specula_gpu::Particle {
                position: q.position,
                size: q.size,
                color: q.color,
                rotation: q.rotation,
                stretch: q.stretch,
                additive: q.additive,
                material: q.material,
                frame: q.frame,
                facing: q.facing,
                capsule: q.capsule,
            });
        }
        facts
    }
}

/// Where a composition's decal lies: level, under the effect's origin (its box projects down
/// onto the ground), turned by the entity's yaw only (a blood stain lies along the way the blow
/// went, as the particles do; a tilted entity's decal stays level), scaled by its scale.
pub fn composite_decal_model(model: &Mat4, size: [f32; 3]) -> Mat4 {
    let p = model.transform_point(Vec3::ZERO);
    let k = Placement::from_model(&model.to_cols_array()).scale;
    // The entity's forward (+Z) on the ground: its yaw (none when it looks straight up or down).
    let f = model.transform_point(Vec3::new(0.0, 0.0, 1.0)) - p;
    let yaw = if f.x * f.x + f.z * f.z > 1e-12 { f.x.atan2(f.z) } else { 0.0 };
    Mat4::from_trs(p, specula_core::math::Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), yaw), Vec3::new(size[0] * k, size[1] * k, size[2] * k))
}

/// One instance's candidates for the frame's budget, one an emitter (`entity` its entity, seen
/// `distance` metres away in `view`; `lost`: its beams' target is gone): as the frame shares its
/// budget, and as the measured check builds its own at its view
/// (`specula_scintilla::pictura::plans`). `expected` is scratch; `counted` says, for each, whether
/// it takes part at all.
#[allow(clippy::too_many_arguments)]
fn push_candidates(inst: &Instance, entity: u64, distance: f32, view: &View, lost: bool, t: f64, expected: &mut Vec<f32>, cands: &mut Vec<Candidate>, counted: &mut Vec<bool>) {
    let effect = inst.effect;
    let px = view.px_per_m(distance);
    expected.resize(effect.emitters.len(), 0.0);
    eval::expected(inst, t, expected);
    for (k, m) in effect.emitters.iter().enumerate() {
        // A beam whose target is lost is dropped (it neither swings to its free length nor takes
        // a share of the budget); the emitter that only keeps an effect's time with its gore left
        // out is never evaluated (specula_effectus::GORE_KEEPER).
        let dropped = lost && m.beam.is_some();
        counted.push(!(unseen(m) || dropped));
        cands.push(Candidate {
            priority: m.priority,
            distance,
            key: entity << 3 | k as u64,
            expected: if unseen(m) || dropped { 0.0 } else { expected[k] },
            // Pixels one particle covers on the mean (the measured check's own measure).
            px_per_particle: specula_scintilla::budget::px_per_particle(inst, m, px, (view.width * view.height) as f32),
            work: eval::work_per_particle(m),
            lod_keep: if dropped { 0.0 } else { lod_keep(view.lod_distance(distance), &m.lod) },
        });
    }
}

/// What each candidate of `pending` is expected to have at `at` seconds (its instance's analytic
/// count; none for one not `counted`): the moments the fill cap's share is held steady over.
fn expected_of_pending(pending: &[Pending], counted: &[bool], at: f64, out: &mut [f32]) {
    for p in pending {
        let n = p.effect.emitters.len();
        eval::expected_of(&p.effect, &p.params, p.start, at, &mut out[p.first..p.first + n]);
    }
    for (x, &c) in out.iter_mut().zip(counted) {
        if !c {
            *x = 0.0;
        }
    }
}

/// The pixels × alpha a particle covers at `ppm` pixels a metre: its square, or for an instance
/// with beams (`long`) its quad lengthened by its stretch (a beam's segment). Other effects keep
/// the square, so their fill and thinning are what they were. A flat particle (facing up, or the
/// plane variant's) covers its projected footprint: its square seen at its own distance and
/// slant, at most the whole view (review 1, finding 6: a ring 30 m across on the ground was
/// priced as a square facing the camera and dropped whole as the player reached it). The particle
/// system's own measure (`specula_scintilla::rarus::quad_px`), which the measured check counts its
/// fill by too.
fn quad_px(q: &eval::Particle, ppm: f32, long: bool, view: &View) -> f32 {
    specula_scintilla::rarus::quad_px(q, ppm, long, &view.sight())
}

/// The box a particle's quad can cover: a rotated square (half diagonal) and its stretch.
fn particle_box(q: &eval::Particle) -> (Vec3, Vec3) {
    let s = Vec3::new(q.stretch[0], q.stretch[1], q.stretch[2]);
    let h = q.size * 0.5 * std::f32::consts::SQRT_2 + 0.5 * s.length();
    let p = Vec3::new(q.position[0], q.position[1], q.position[2]);
    (p - Vec3::new(h, h, h), p + Vec3::new(h, h, h))
}

fn add_stats(a: &mut EvalStats, b: &EvalStats) {
    a.offscreen += b.offscreen;
    a.live += b.live;
    a.drawn += b.drawn;
    a.thinned += b.thinned;
    a.killed += b.killed;
    a.dropped += b.dropped;
    a.visited += b.visited;
    a.work += b.work;
}

/// Ascending order of `f` as unsigned bits (NaN as 0).
fn order_bits(f: f32) -> u32 {
    let f = if f.is_nan() { 0.0 } else { f };
    let b = f.to_bits();
    if b >> 31 == 1 {
        !b
    } else {
        b | 0x8000_0000
    }
}

/// The world box of the unit box under `m`.
fn box_bounds(m: &Mat4) -> (Vec3, Vec3) {
    let mut lo = Vec3::new(f32::MAX, f32::MAX, f32::MAX);
    let mut hi = Vec3::new(f32::MIN, f32::MIN, f32::MIN);
    for i in 0..8 {
        let p = m.transform_point(Vec3::new(if i & 1 == 0 { -0.5 } else { 0.5 }, if i & 2 == 0 { -0.5 } else { 0.5 }, if i & 4 == 0 { -0.5 } else { 0.5 }));
        lo = lo.min(p);
        hi = hi.max(p);
    }
    (lo, hi)
}

impl crate::Engine {
    /// Parses the built-in effects on a worker (once per run; the engine thread waits for the
    /// result only if it needs them before the worker is done).
    pub(crate) fn warm_effects(&mut self) {
        let o = crate::workers::Offload::engine(crate::workers::JobKind::Warm);
        let _ = self.offload(o, |_| specula_scintilla::library::builtins().len(), |_, _| {});
    }

    /// Builds the frame's effects (and effect lights) for `view` at `t`.
    pub(crate) fn build_effects(&mut self, view: &View, t: f64, include_ui: bool, lights: &mut Vec<specula_gpu::PointLight>, window: bool) {
        let _z = specula_core::profile::zone("vfx");
        let ground = self.models.ground().cloned();
        self.vfx.build(&mut self.gpu, &self.world, self.world_generation, ground.as_deref(), view, t, include_ui, lights, window);
        self.compose_effects_later();
    }

    /// Hands the compositions the effect library asked for to the workers (each answer comes
    /// back to [`crate::vfx::Library::arrived`] on the engine thread, with the analytic flash
    /// rule's figure for it). Composing an entry with its arguments (0.7 to 17 ms) never runs on
    /// the engine thread; at most [`crate::vfx::MAX_IN_FLIGHT`] are on the workers at once.
    /// Until an instance's are back it is not drawn (a frame or two), and a capture waits for it
    /// ([`Engine::vfx_textures_waiting`]).
    pub(crate) fn compose_effects_later(&mut self) {
        for w in self.vfx.library.take_wanted() {
            let o = crate::workers::Offload::engine(crate::workers::JobKind::Warm);
            let r = match w {
                crate::vfx::Wanted::Compose { epoch, slot, name, args, effects } => {
                    let label = name.clone();
                    self.offload(
                        o,
                        move |_| crate::effectus_compose::job(&name, args.as_ref(), &effects),
                        move |e, made| {
                            let (made, hz) = made.unwrap_or_else(|f| (Err(crate::effectus::Refusal { code: "internal", field: "vfx.effect", message: format!("composing '{label}' failed on a worker: {f:?}"), project_says: None }), 0.0));
                            e.vfx.library.arrived(epoch, slot, made, hz);
                        },
                    )
                }
            };
            debug_assert!(r.is_ok(), "an engine job is never refused");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{EntityKey, Shape, SpawnSpec, UpdateSpec};

    /// **The frame and the measured check thin alike** (`specula_scintilla::rarus`): an instance
    /// seen from the check's own view (3 m, 60°, 1280×720) gets, at every frame of a dense
    /// effect's life past the fill cap, bit for bit the plans from the frame's own budget code
    /// (`push_candidates`, `allocate_steady` over the instance's expected counts) that the check
    /// draws by (`pictura::plans`), under the check's caps; and the frame's cut of what was
    /// evaluated counts pixels in the same view by the same measure.
    #[test]
    fn the_frame_and_the_measured_check_thin_alike() {
        use specula_scintilla::{budget, pictura, rarus};
        let text = r##"{"emitters": [
            {"name": "puffs", "rate": 200, "duration": 3, "lifetime": [2, 3], "shape": {"kind": "sphere", "radius": 1}, "speed": [0.1, 0.3], "size": 1.2, "color": "#808080", "alpha": [[0, 0.5], [1, 0.5]], "texture": "soft"},
            {"name": "burst", "bursts": [{"time": 1, "count": 300}], "lifetime": [1, 1.5], "shape": {"kind": "sphere", "radius": 1}, "speed": [0.1, 0.3], "size": 1.5, "color": "#303030", "alpha": [[0, 0.6], [1, 0.6]], "texture": "soft"}
        ]}"##;
        let fx = Arc::new(Effect::parse_unchecked(&Json::parse(text).unwrap()).unwrap());
        let seed = eval::seed_of(1, 0.0, 0);
        let inst = Instance::new(&fx, specula_scintilla::Params::default(), seed, 0.0, Placement::at([0.0; 3]));
        let view = View { view_proj: Mat4::IDENTITY, eye: Vec3::new(0.0, 0.0, pictura::EYE_DISTANCE), forward: Vec3::new(0.0, 0.0, -1.0), ortho: None, fov_y_deg: pictura::FOV_Y_DEG, width: pictura::WIDTH, height: pictura::HEIGHT };
        assert_eq!(view.sight(), rarus::Sight::check());
        let screen = (view.width * view.height) as f32;
        let (mut cands, mut counted, mut expected, mut shares) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut scratch = budget::Scratch::default();
        let mut thin = pictura::Thin::default();
        let mut thinned = 0;
        for i in 0..300 {
            let t = f64::from(i) / 60.0;
            let (lo, hi) = eval::bounds(&inst, t);
            let centre = (Vec3::new(lo[0], lo[1], lo[2]) + Vec3::new(hi[0], hi[1], hi[2])) * 0.5;
            let distance = (centre - view.eye).length();
            cands.clear();
            counted.clear();
            push_candidates(&inst, 1, distance, &view, false, t, &mut expected, &mut cands, &mut counted);
            let pending = [Pending { entity: 1, effect: Arc::clone(&fx), params: inst.params, start: 0.0, seed, placement: inst.placement, distance, first: 0, target: None, long: false }];
            let mut at = |s: f64, out: &mut [f32]| expected_of_pending(&pending, &counted, s, out);
            budget::allocate_steady(&cands, pictura::MAX_PARTICLES as f32, f32::MAX, pictura::MAX_FILL * screen, t, &mut at, &mut scratch, &mut shares);
            pictura::plans(&inst, t, &mut thin);
            for (k, (s, p)) in shares.iter().zip(&thin.plans).enumerate() {
                let same = (s.keep.to_bits(), s.size_boost.to_bits(), s.fade_top.to_bits(), s.fade_band.to_bits()) == (p.keep.to_bits(), p.size_boost.to_bits(), p.fade_top.to_bits(), p.fade_band.to_bits());
                assert!(same, "frame {i}, emitter {k}: the frame shares {s:?}, the check plans {p:?}");
                thinned += usize::from(s.keep < 1.0);
            }
        }
        assert!(thinned > 100, "the effect is thinned in most frames ({thinned})");
    }

    /// An effect's light dies down with its particles: over its last second it never rises, never
    /// falls by more than a tenth of its full level between two frames at 60 Hz (where the
    /// particles' own lives allow: a life of l seconds fades a burst by 1/(60 l) a frame), and is
    /// out no later than its last particle. Before, it stayed full and then went out at once.
    #[test]
    fn an_effects_light_fades_with_its_particles_and_never_steps() {
        let fx = crate::effectus::Effects::default();
        for (name, args) in [("fire", r#"{"duration": 2}"#), ("torch", r#"{"duration": 1.5}"#), ("campfire", r#"{"duration": 3}"#), ("explosion", "{}"), ("impact", "{}"), ("sparks", r#"{"duration": 1}"#), ("dust_puff", "{}")] {
            let a = Json::parse(args).unwrap();
            let (e, _) = crate::effectus_compose::compose_now(name, Some(&a).filter(|a| a.as_object().is_some_and(|o| !o.is_empty())), &fx).unwrap();
            let end = f64::from(e.finished_after().expect("it ends"));
            let min_life = e.emitters.iter().map(|m| f64::from(m.lifetime[0].min(m.lifetime[1]))).fold(f64::INFINITY, f64::min);
            let allowed = (1.0 / (60.0 * min_life)).max(0.1) + 1e-6;
            let mut prev = light_fade(&e, end - 1.0);
            let mut t = end - 1.0;
            while t < end + 0.2 {
                t += 1.0 / 60.0;
                let f = light_fade(&e, t);
                assert!(f <= prev + 1e-6, "{name}: rises at {t:.3} s ({prev} -> {f})");
                assert!(prev - f <= allowed as f32, "{name}: a step of {} at {t:.3} s (allowed {allowed:.3})", prev - f);
                prev = f;
            }
            assert_eq!(light_fade(&e, end), 0.0, "{name}: out with its last particle");
            assert!(light_fade(&e, end - 0.5 * min_life) > 0.0 || name == "explosion" || name == "impact", "{name}: still glowing just before");
            if let Some(l) = &e.light {
                assert_eq!(light_level(&e, l, end + 0.01, 7), 0.0, "{name}");
            }
        }
        // A loop that plays until removed keeps its light.
        let (e, _) = crate::effectus_compose::compose_now("fire", None, &fx).unwrap();
        assert_eq!(light_fade(&e, 1000.0), 1.0);
    }

    #[test]
    fn budgets_parse_per_adapter() {
        let t = VfxTable::parse(&specula_core::toml::parse("max_particles = 3000\n[integrated]\nfill_cap = 1.0\n").unwrap()).unwrap();
        assert_eq!(t.budget("integrated").max_particles, 3000);
        assert_eq!(t.budget("integrated").fill_cap, 1.0);
        assert_eq!(t.budget("discrete").fill_cap, 3.0);
        assert!(VfxTable::parse(&specula_core::toml::parse("max_partcles = 3\n").unwrap()).unwrap_err().contains("unknown key"));
        assert!(VfxTable::parse(&specula_core::toml::parse("lights = 99\n").unwrap()).is_err());
    }

    #[test]
    fn the_library_reads_world_effects_and_reports_bad_ones() {
        let mut w = World::default();
        let mut lib = Library::default();
        lib.refresh(&w, 0);
        assert!(lib.get("fire").is_some() && lib.get("mine").is_none());
        // Tagged outside /vfx: ignored (it can't shadow the library's own), and reported.
        let mine = || {
            let mut s = SpawnSpec::new(Shape::Group);
            s.name = Some("mine".into());
            s.tags.insert(EFFECT_TAG.into());
            s.props = Json::parse(r#"{"vfx_effect": {"emitters": [{"rate": 3}]}}"#).unwrap();
            s
        };
        let stray = w.spawn(mine(), "t").unwrap().id;
        lib.refresh(&w, 0);
        assert!(lib.get("mine").is_none() && lib.problems[0].contains("outside /vfx"), "{:?}", lib.problems);
        w.delete(&EntityKey::Id(stray), None).unwrap();
        let mut g = SpawnSpec::new(Shape::Group);
        g.name = Some(LIBRARY_GROUP.into());
        w.spawn(g, "t").unwrap();
        let mut s = mine();
        s.parent = Some(EntityKey::Path(format!("/{LIBRARY_GROUP}")));
        let id = w.spawn(s, "t").unwrap().id;
        lib.refresh(&w, 0);
        assert!(lib.get("mine").is_some(), "{:?}", lib.problems);
        let rev = lib.revision;
        w.update(&EntityKey::Id(id), UpdateSpec { props: Some(Json::parse(r#"{"vfx_effect": {"emitters": [{"rate": 9000}]}}"#).unwrap()), ..Default::default() }, "t").unwrap();
        lib.refresh(&w, 0);
        assert!(lib.get("mine").is_none());
        assert!(lib.problems[0].contains("rate"), "{:?}", lib.problems);
        assert_ne!(lib.revision, rev);
        let mut fire = SpawnSpec::new(Shape::Group);
        fire.name = Some("fire".into());
        fire.tags.insert(EFFECT_TAG.into());
        fire.props = Json::parse(r#"{"vfx_effect": {"emitters": [{"rate": 3}]}}"#).unwrap();
        fire.parent = Some(EntityKey::Path(format!("/{LIBRARY_GROUP}")));
        w.spawn(fire, "t").unwrap();
        lib.refresh(&w, 0);
        assert!(lib.problems.iter().any(|p| p.contains("built-in")), "{:?}", lib.problems);
    }

    #[test]
    fn components_round_trip_through_the_world() {
        let mut w = World::default();
        w.set_clock_s(5.0);
        let mut s = SpawnSpec::new(Shape::Group);
        s.vfx = Some(VfxSpec::new("fire"));
        let id = w.spawn(s, "t").unwrap().id;
        let e = w.get(id).unwrap();
        assert_eq!(e.vfx.as_ref().unwrap().start, Some(5.0), "starts at the world time");
        assert_eq!(w.fx_entities().count(), 1);
        let h = w.state_hash();
        w.update(&EntityKey::Id(id), UpdateSpec { vfx: Some(None), ..Default::default() }, "t").unwrap();
        assert_eq!(w.fx_entities().count(), 0);
        assert_ne!(w.state_hash(), h, "components are world data");
        let decal = DecalSpec::parse(&Json::from("scorch")).unwrap();
        w.update(&EntityKey::Id(id), UpdateSpec { decal: Some(Some(decal)), ..Default::default() }, "t").unwrap();
        assert_eq!(w.fx_entities().count(), 1);
        let json = w.get(id).unwrap().to_json("/x");
        assert_eq!(json.get("decal").and_then(|d| d.get("texture")).and_then(Json::as_str), Some("scorch"));
    }

    /// A world with effects as an earlier engine saved it, before effects had targets: loaded, it
    /// hashes exactly as it did then, and saved again it writes no field it didn't have.
    #[test]
    fn a_saved_world_with_effects_hashes_as_before() {
        let files: &[(&str, &str)] = &[("world.json", include_str!("vfx_fixture/world.json"))];
        let read = |name: &str| files.iter().find(|(n, _)| *n == name).map(|(_, t)| t.replace("\r\n", "\n")).ok_or_else(|| crate::persist::PersistError::new("missing", name.to_owned()));
        let (w, _) = crate::persist::load_with(read).unwrap();
        assert_eq!(w.fx_entities().count(), 5);
        assert_eq!(w.state_hash(), GOLDEN_SAVED_WORLD, "a world saved before targets hashes as it did");
        for (name, text) in crate::persist::render(&w) {
            let old = files.iter().find(|(n, _)| *n == name).map(|(_, t)| t.replace("\r\n", "\n"));
            if let Some(old) = old {
                assert_eq!(text, old, "{name} saves as it did");
            }
        }
    }

    const GOLDEN_SAVED_WORLD: u64 = 6_963_218_272_581_107_155;

    fn cube_at(x: f32) -> SpawnSpec {
        let mut s = SpawnSpec::new(Shape::Cube);
        s.position = Vec3::new(x, 1.0, 0.0);
        s
    }

    fn aimed(w: &World, id: u64) -> Aim {
        let e = w.get(id).unwrap();
        aim(w, e, e.vfx.as_ref().unwrap())
    }

    /// The effect rules on each step, as the write policy runs them.
    fn rules(w: &World, c: &crate::world::Change) -> Result<(), crate::world::WorldError> {
        write_rules(w, std::slice::from_ref(c))
    }

    /// A beam aimed at an entity holds its id, as parents and joints do: it follows the entity,
    /// still ends on it after a save and a load (the world a wholesale replacement loads), is
    /// dropped while the entity is deleted (no other entity ever takes the id) and finds it
    /// again when the delete is undone.
    #[test]
    fn a_beam_keeps_its_target_through_a_load_a_delete_and_an_undo() {
        use crate::journal::{commit, Journal, Kind, UndoRequest};
        let mut w = World::default();
        w.set_recording(crate::world::Recording::Full);
        let mut j = Journal::default();
        let target = commit(&mut w, &mut j, 0, "ann", Kind::Spawn, Some(&mut rules), |w| w.spawn(cube_at(5.0), "ann").map(|e| e.id)).unwrap().0;
        let mut s = SpawnSpec::new(Shape::Group);
        s.vfx = Some(VfxSpec { to_entity: Some(target), ..VfxSpec::new("fire") });
        let holder = commit(&mut w, &mut j, 0, "ann", Kind::Spawn, Some(&mut rules), |w| w.spawn(s, "ann").map(|e| e.id)).unwrap().0;
        assert_eq!(aimed(&w, holder), Aim::At([5.0, 1.0, 0.0]));
        commit(&mut w, &mut j, 0, "ann", Kind::Set, Some(&mut rules), |w| w.update(&EntityKey::Id(target), UpdateSpec { position: Some(Vec3::new(2.0, 3.0, -1.0)), ..Default::default() }, "ann").map(|_| ())).unwrap();
        assert_eq!(aimed(&w, holder), Aim::At([2.0, 3.0, -1.0]), "it follows its target");
        // Saved and loaded (what world_load and save_read replace the live world with).
        let files = crate::persist::render(&w);
        let read = |f: &str| files.iter().find(|(n, _)| n == f).map(|(_, t)| t.clone()).ok_or_else(|| crate::persist::PersistError::new("not_found", f));
        let (back, _) = crate::persist::load_with(read).unwrap();
        assert_eq!(back.get(holder).unwrap().vfx.as_ref().unwrap().to_entity, Some(target));
        assert_eq!(aimed(&back, holder), Aim::At([2.0, 3.0, -1.0]), "a load keeps ids");
        assert_eq!(back.state_hash(), w.state_hash());
        // Deleted: dropped, and the id is never handed out again.
        commit(&mut w, &mut j, 0, "ann", Kind::Delete, Some(&mut rules), |w| w.delete(&EntityKey::Id(target), None).map(|_| ())).unwrap();
        assert_eq!(aimed(&w, holder), Aim::Lost(target));
        let other = commit(&mut w, &mut j, 0, "ann", Kind::Spawn, Some(&mut rules), |w| w.spawn(cube_at(9.0), "ann").map(|e| e.id)).unwrap().0;
        assert_ne!(other, target);
        assert_eq!(aimed(&w, holder), Aim::Lost(target), "a later entity never takes the target's place");
        // Both undone: the target is back under its id, and the beam ends on it again.
        j.undo(&mut w, 0, "ann", &UndoRequest { ids: None, count: 2, force: false }, None).unwrap();
        assert_eq!(aimed(&w, holder), Aim::At([2.0, 3.0, -1.0]), "an undone delete brings the target back");
    }

    /// The effect rules refuse a target that isn't there (an id the next spawn would take), and a
    /// saved instance aiming at a transient entity (its id names another after a load); at
    /// evaluation, an instance that got there another way (an exempt writer) is dropped.
    #[test]
    fn a_target_must_be_there_and_saved_like_its_beam() {
        let mut w = World::default();
        w.set_recording(crate::world::Recording::Full);
        let saved = w.spawn(cube_at(1.0), "t").unwrap().id;
        let mut t = cube_at(2.0);
        t.transient = true;
        let shown = w.spawn(t, "game").unwrap().id;
        let _ = w.take_changes();
        let aim_at = |w: &mut World, to: u64, transient: bool| {
            let mut s = SpawnSpec::new(Shape::Group);
            s.transient = transient;
            s.vfx = Some(VfxSpec { to_entity: Some(to), ..VfxSpec::new("fire") });
            let id = w.spawn(s, "t").unwrap().id;
            let c = w.take_changes();
            (id, write_rules(w, &c))
        };
        let (a, ok) = aim_at(&mut w, saved, false);
        assert!(ok.is_ok() && aimed(&w, a) == Aim::At([1.0, 1.0, 0.0]));
        let (b, err) = aim_at(&mut w, shown, false);
        assert_eq!(err.unwrap_err().code, "transient_target");
        assert_eq!(aimed(&w, b), Aim::Lost(shown), "a saved beam at a transient entity isn't drawn");
        let (c, ok) = aim_at(&mut w, shown, true);
        assert!(ok.is_ok() && aimed(&w, c) == Aim::At([2.0, 1.0, 0.0]), "a transient beam may aim at one");
        let (d, err) = aim_at(&mut w, 999, false);
        assert_eq!(err.unwrap_err().code, "not_found");
        assert_eq!(aimed(&w, d), Aim::Lost(999));
        // A point needs no entity.
        let mut s = SpawnSpec::new(Shape::Group);
        s.vfx = Some(VfxSpec { to: Some([0.0, 4.0, 0.0]), ..VfxSpec::new("fire") });
        let e = w.spawn(s, "t").unwrap().id;
        let c = w.take_changes();
        assert!(write_rules(&w, &c).is_ok());
        assert_eq!(aimed(&w, e), Aim::At([0.0, 4.0, 0.0]));
    }

    #[test]
    fn views_project_and_cull() {
        let cam = crate::sight::Camera::new(Vec3::new(0.0, 2.0, 10.0), Vec3::ZERO, 50.0);
        let v = View::of(&cam, 640, 360);
        assert!(v.sees(Vec3::new(-1.0, -1.0, -1.0), Vec3::ONE));
        assert!(!v.sees(Vec3::new(-1.0, -1.0, 20.0), Vec3::new(1.0, 1.0, 22.0)), "behind the eye");
        let r = v.screen_rect(Vec3::new(-1.0, -1.0, -1.0), Vec3::ONE).unwrap();
        assert!(r[0] > 200 && r[0] + r[2] < 440, "{r:?}");
        assert!((v.px_per_m(10.0) - 360.0 * 0.5 / (25f32.to_radians().tan() * 10.0)).abs() < 1e-3);
        assert_eq!(v.lod_distance(42.0), 42.0, "a perspective view's LOD is the eye's distance");
    }

    #[test]
    fn flat_particles_cost_their_footprint() {
        // Eye height, looking ahead and down a little, as a player does (review 1, finding 6).
        let cam = crate::sight::Camera::new(Vec3::new(0.0, 1.7, 0.0), Vec3::new(0.0, 1.0, -10.0), 60.0);
        let view = View::of(&cam, 1280, 720);
        let screen = 1280.0 * 720.0;
        let ring = |z: f32, y: f32| eval::Particle { position: [0.0, y, z], size: 30.0, color: [1.0, 1.0, 1.0, 0.5], facing: [0.0, 1.0, 0.0], ..eval::Particle::default() };
        let px = |q: &eval::Particle| quad_px(q, view.px_per_m(-q.position[2]), false, &view);
        // Near: a ring 30 m across, 6 m ahead on the ground, is at most the view (× its alpha),
        // under the fill cap of 1.5 screens: drawn, not dropped whole.
        let near = px(&ring(-6.0, 0.0));
        assert!(near > 0.1 * screen && near <= 0.5 * screen + 1.0, "{near}");
        // Far: smaller.
        let far = px(&ring(-80.0, 0.0));
        assert!(far > 0.0 && far < near, "{far} {near}");
        // Edge-on (its plane through the eye): next to nothing.
        let edge = px(&ring(-6.0, 1.7));
        assert!(edge < 1.0, "{edge}");
        // Facing the camera: the square, as before.
        let q = eval::Particle { size: 0.5, color: [1.0; 4], ..eval::Particle::default() };
        assert_eq!(quad_px(&q, 100.0, false, &view), 2500.0);
    }

    #[test]
    fn an_orthographic_view_thins_by_its_scale_not_its_eye() {
        let lod = specula_scintilla::effect::Lod::default();
        // A 2D game's view: the eye 100 m back, past every default `lod.end`.
        let near = View::of(&crate::sight::Camera::view_2d(0.0, 0.0, 5.0), 960, 540);
        assert_eq!(lod_keep(near.lod_distance(100.0), &lod), 1.0, "a 5 m tall 2D view draws every particle");
        // The LOD distance is where a perspective view of the same angle draws a metre as large.
        let d = near.lod_distance(100.0);
        let persp = View { ortho: None, ..near };
        assert!((persp.px_per_m(d) - near.px_per_m(100.0)).abs() < 1e-2, "{} vs {}", persp.px_per_m(d), near.px_per_m(100.0));
        // Zoomed far out, a 2D view thins as a far perspective view does.
        let far = View::of(&crate::sight::Camera::view_2d(0.0, 0.0, 200.0), 960, 540);
        assert_eq!(lod_keep(far.lod_distance(100.0), &lod), lod.min);
    }

    /// The wind effects drift by is the world's: each change recorded at the world time it took
    /// effect and hashed with the world, the same for the same writes at the same times, whether
    /// or not an engine drew a frame (review 2 of the particle lane, finding 7: two engines drew
    /// the same smoke at the same time in different places, by the frames each had drawn).
    #[test]
    fn the_wind_effects_drift_by_is_the_worlds() {
        let patch = |j: &str| crate::tools::parse_env(&Json::parse(j).unwrap()).unwrap();
        let make = || {
            let mut w = World::default();
            w.set_clock_s(12.5);
            w.set_env(&patch(r#"{"wind": {"direction": [1, 0, 0], "strength": 2}}"#)).unwrap();
            w
        };
        let calm = World::default();
        assert!(calm.env().wind_history.changes().is_empty(), "a world whose wind never changed has no history");
        let (a, b) = (make(), make());
        assert_eq!(a.state_hash(), b.state_hash());
        assert_ne!(a.state_hash(), calm.state_hash(), "the history is hashed");
        let wind = a.env().effects_wind();
        assert_eq!(wind, b.env().effects_wind());
        let d = crate::world::Env::default().light.wind;
        assert_eq!(wind.drift(0.0, 12.0), eval::Wind::steady(d.direction, d.strength, d.gust).drift(0.0, 12.0), "the world's first wind before the change");
        let after = wind.drift(12.5, 13.5);
        assert!(after[0] > 1.5 && after[2].abs() < 1e-4, "{after:?}");
        // A later change adds to it, from its own time.
        let mut c = make();
        c.set_clock_s(30.0);
        c.set_env(&patch(r#"{"wind": {"strength": 0}}"#)).unwrap();
        assert_eq!(c.env().wind_history.changes().iter().map(|x| x.0).collect::<Vec<_>>(), [f64::NEG_INFINITY, 12.5, 30.0]);
        assert_eq!(c.env().effects_wind().drift(31.0, 40.0)[0], 0.0);
    }

    /// A world with one instance per name (compositions are made by the test: a worker does it
    /// in the engine).
    fn played_world(specs: &[(&str, VfxSpec)]) -> (World, Library, Vec<u64>) {
        let mut w = World::default();
        let ids = specs
            .iter()
            .map(|(name, v)| {
                let mut s = SpawnSpec::new(Shape::Group);
                s.name = Some((*name).into());
                s.vfx = Some(v.clone());
                w.spawn(s, "t").unwrap().id
            })
            .collect();
        (w, Library::default(), ids)
    }

    /// No flash verdict is ever waited for (the lead, 2026-11-25: "the flash check is an
    /// author's tool; the governor is the guarantee"): an instance with params is drawn as soon
    /// as its composition is back, whatever its params; a library entry with params that flash
    /// is accepted by the write (its rule needs the composed effect) and drawn; and what the
    /// analytic rule says of a composition is worked out where it is made and kept with it, the
    /// same wherever and whenever it was made.
    #[test]
    fn an_instance_waits_for_its_composition_only_never_for_a_flash_verdict() {
        let calm = VfxSpec { args: Some(Json::parse(r#"{"radius": 0.07771}"#).unwrap()), params: Params { size: 1.2, ..Params::default() }, ..VfxSpec::new("fire") };
        let loud = VfxSpec { args: Some(Json::parse(r#"{"rate": 77.71}"#).unwrap()), params: Params { rate: 40.0, size: 20.0, intensity: 10.0, ..Params::default() }, ..VfxSpec::new("sparks") };
        let (w, mut lib, ids) = played_world(&[("calm", calm.clone()), ("loud", loud.clone())]);
        lib.refresh(&w, 0);
        assert_eq!(lib.played(ids[0], &calm).err(), Some(NotDrawn::Composing));
        lib.compose_wanted_now();
        assert!(lib.played(ids[0], &calm).is_ok() && lib.played(ids[1], &loud).is_ok(), "drawn once composed, params or none");
        assert_eq!(lib.composing(), 0, "nothing else is waited for");
        lib.refresh(&w, 0);
        assert!(lib.take_wanted().is_empty(), "no flash job is ever asked");
        // A write of a library entry with flashing params is accepted on names, units and ranges.
        assert!(write_rules(&w, &[crate::world::Change::Spawn { path: "/loud".into(), after: Box::new(w.get(ids[1]).unwrap().clone()) }]).is_ok());
        // The rule's figure is the composition's own (made with it, kept in the store).
        let fx = lib.effects();
        let a = crate::effectus_compose::stored_with_rule("fire", crate::effectus::split(calm.args.as_ref()).composed.as_ref(), &fx).expect("stored").1;
        let (made, b) = crate::effectus_compose::job("fire", crate::effectus::split(calm.args.as_ref()).composed.as_ref(), &fx);
        assert!(made.is_ok() && a == b && a <= specula_scintilla::effect::MAX_FLASH_HZ, "{a} {b}");
        assert!(lib.rule_over(ids[0], &calm).is_none() && lib.rule_flashing().next().is_none());
    }

    /// A composition that fails (here as a worker would answer it) is not drawn and says why:
    /// an argument set inside its ranges is accepted by the write without composing, so this is
    /// how such a failure shows.
    #[test]
    fn a_composition_that_fails_is_not_drawn_and_says_why() {
        let v = VfxSpec { args: Some(Json::parse(r#"{"radius": 0.0333}"#).unwrap()), ..VfxSpec::new("fire") };
        let (w, mut lib, ids) = played_world(&[("odd", v.clone())]);
        lib.refresh(&w, 0);
        let wanted = lib.take_wanted();
        let Some(Wanted::Compose { epoch, slot, .. }) = wanted.into_iter().next() else { panic!("a composition asked") };
        lib.arrived(epoch, slot, Err(crate::effectus::Refusal { code: "invalid_effect_args", field: "vfx.args", message: "'fire' does not compose: a test's fault".into(), project_says: None }), 0.0);
        assert_eq!(lib.played(ids[0], &v).err(), Some(NotDrawn::Refused));
        assert!(lib.why(ids[0], &v).contains("a test's fault"), "{}", lib.why(ids[0], &v));
        assert_eq!(lib.composing(), 0, "a capture does not wait for it");
    }

    /// The workers' queue is bounded under a flood: 2,000 distinct compositions asked in one
    /// tick put at most MAX_IN_FLIGHT jobs on the workers at once, the library holds at most
    /// MAX_COMPOSED, the rest are said (in entity id order), and everything held is composed in
    /// the end; nothing is asked twice.
    #[test]
    fn a_flood_of_distinct_compositions_never_floods_the_workers() {
        let specs: Vec<(String, VfxSpec)> = (0..2000).map(|i| (format!("f{i:04}"), VfxSpec { args: Some(Json::parse(&format!(r#"{{"radius": {}}}"#, 0.0501234 + f64::from(i) * 0.000377)).unwrap()), ..VfxSpec::new("fire") })).collect();
        let refs: Vec<(&str, VfxSpec)> = specs.iter().map(|(n, v)| (n.as_str(), v.clone())).collect();
        let (w, mut lib, ids) = played_world(&refs);
        lib.refresh(&w, 0);
        assert_eq!(lib.held(), crate::effectus::MAX_COMPOSED);
        let mut asked = 0;
        loop {
            let wanted = lib.take_wanted();
            assert!(wanted.len() <= MAX_IN_FLIGHT && lib.in_flight() <= MAX_IN_FLIGHT, "{} on the workers", lib.in_flight());
            // Nothing more is handed out while the workers hold their share.
            assert!(lib.take_wanted().is_empty());
            if wanted.is_empty() {
                break;
            }
            asked += wanted.len();
            for x in wanted {
                let Wanted::Compose { epoch, slot, name, args, effects } = x;
                let (made, hz) = crate::effectus_compose::job(&name, args.as_ref(), &effects);
                lib.arrived(epoch, slot, made, hz);
            }
            lib.refresh(&w, 0);
        }
        assert_eq!(asked, crate::effectus::MAX_COMPOSED, "each held composition asked once");
        assert_eq!(lib.composing(), 0);
        let p = lib.over_problem().expect("the rest are said");
        assert!(p.starts_with(&format!("{} instances", 2000 - crate::effectus::MAX_COMPOSED)) && p.contains("/f0256"), "{p}");
        assert!(ids[..crate::effectus::MAX_COMPOSED].iter().zip(&refs).all(|(id, (_, v))| lib.played(*id, v).is_ok()));
        assert_eq!(lib.played(ids[1999], &refs[1999].1).err(), Some(NotDrawn::Over));
    }

    /// Per tick an instance costs no work that grows with its arguments: its key is worked out
    /// once when its arguments change (the allocation count is held by tests/effects_alloc.rs).
    #[test]
    fn an_instances_key_is_worked_out_once_when_its_arguments_change() {
        let specs: Vec<(String, VfxSpec)> = (0..2000).map(|i| (format!("t{i}"), VfxSpec { args: Some(Json::parse(&format!(r#"{{"radius": 0.3, "seed": {i}}}"#)).unwrap()), ..VfxSpec::new("fire") })).collect();
        let refs: Vec<(&str, VfxSpec)> = specs.iter().map(|(n, v)| (n.as_str(), v.clone())).collect();
        let (mut w, _, ids) = played_world(&refs);
        let mut vfx = Vfx::new(&std::env::temp_dir());
        for k in 0..100 {
            vfx.tick(&w, 0, f64::from(k) / 60.0);
            vfx.library.compose_wanted_now();
        }
        assert_eq!(vfx.library.keys_computed, 2000, "once each over 100 ticks");
        assert!(ids.iter().zip(&refs).all(|(id, (_, v))| vfx.library.played(*id, v).is_ok()));
        // A changed argument is worked out again, once; a changed seed is not a change.
        w.update(&EntityKey::Id(ids[7]), UpdateSpec { vfx: Some(Some(VfxSpec { args: Some(Json::parse(r#"{"radius": 0.4}"#).unwrap()), ..VfxSpec::new("fire") })), ..UpdateSpec::default() }, "t").unwrap();
        w.update(&EntityKey::Id(ids[8]), UpdateSpec { vfx: Some(Some(VfxSpec { args: Some(Json::parse(r#"{"seed": 99, "radius": 0.3}"#).unwrap()), ..VfxSpec::new("fire") })), ..UpdateSpec::default() }, "t").unwrap();
        for k in 100..110 {
            vfx.tick(&w, 0, f64::from(k) / 60.0);
            vfx.library.compose_wanted_now();
        }
        assert_eq!(vfx.library.keys_computed, 2001);
        assert_eq!(vfx.library.held(), 2);
    }

    /// A world-space trail's track is recorded from the instance's first tick whether or not its
    /// composition is back: the same moving instance composed at once and composed 30 ticks
    /// late gives the same track and, once drawn, the same particles at the same time.
    #[test]
    fn a_trails_track_and_particles_do_not_depend_on_when_its_composition_came_back() {
        let v = VfxSpec { args: Some(Json::parse(r#"{"size": 1.3}"#).unwrap()), ..VfxSpec::new("trail") };
        let run = |late: u32| {
            let (mut w, _, ids) = played_world(&[("comet", v.clone())]);
            let mut vfx = Vfx::new(&std::env::temp_dir());
            for k in 0..60u32 {
                w.update(&EntityKey::Id(ids[0]), UpdateSpec { position: Some(Vec3::new(k as f32 * 0.1, 1.0, 0.0)), ..UpdateSpec::default() }, "t").unwrap();
                vfx.tick(&w, 0, f64::from(k + 1) / 60.0);
                if k >= late {
                    vfx.library.compose_wanted_now();
                }
            }
            let spec = w.get(ids[0]).unwrap().vfx.clone().unwrap();
            let effect = Arc::clone(vfx.library.played(ids[0], &spec).expect("drawn"));
            assert!(effect.world_space(), "the trail keeps its particles where they were born");
            let track = vfx.track(ids[0]).expect("a track").clone();
            let e = w.get(ids[0]).unwrap();
            let inst = Instance { effect: &effect, params: spec.params, seed: eval::seed_of(e.id, 0.0, vfx.library.seed_of(e.id, &spec)), start: spec.start.unwrap_or(0.0), placement: Placement::from_model(&e.model().to_cols_array()), track: Some(&track), ground: None, target: None, wind: eval::Wind::NONE };
            let plans: Vec<EmitterPlan> = effect.emitters.iter().map(|_| EmitterPlan::default()).collect();
            let mut out = Vec::new();
            let mut st = EvalStats::default();
            eval::evaluate(&inst, 1.0, &plans, 100_000, u64::MAX, &mut out, &mut st);
            (track.len(), out.iter().map(|p| (p.position, p.size)).collect::<Vec<_>>())
        };
        let (n0, p0) = run(0);
        let (n1, p1) = run(30);
        assert_eq!(n0, 60, "a sample a tick from the first");
        assert_eq!((n0, &p0), (n1, &p1), "the same track and particles, composed at once or 30 ticks late");
        assert!(!p0.is_empty());
    }

    /// A burst of any count of cycles Scintilla allows fades its light in closed form: a burst
    /// of 200 cycles 0.1 s apart (its particles live 0.5 s) is lit just after its last birth and
    /// dies down smoothly (before, only 64 cycles were counted and it went from 1 to 0 in a
    /// frame); the closed form equals the sum over every cycle.
    #[test]
    fn a_bursts_light_fades_in_closed_form_for_every_cycle_count() {
        let e = Effect::parse(&Json::parse(r##"{"emitters": [{"bursts": [{"time": 0, "count": 5, "cycles": 200, "interval": 0.1}], "lifetime": 0.5, "size": 0.2, "color": "#ffaa33", "emissive": 2}], "light": {"color": "#ffaa33", "intensity": 2, "range": 4}}"##).unwrap()).unwrap();
        let end = f64::from(e.finished_after().unwrap());
        let last = end - 0.5;
        assert!(light_fade(&e, last + 1.0 / 60.0) > 0.9, "lit just after its last birth: {}", light_fade(&e, last + 1.0 / 60.0));
        let mut prev = 1.0f32;
        let mut t = last;
        while t < end {
            t += 1.0 / 60.0;
            let f = light_fade(&e, t);
            assert!(f <= prev + 1e-6 && prev - f <= 0.1, "a step at {t}: {prev} -> {f}");
            prev = f;
        }
        assert_eq!(light_fade(&e, end), 0.0);
        for (a0, i, n, l) in [(19.93, 0.1, 200u32, 0.5), (0.05, 0.1, 3, 0.5), (3.0, 0.0, 7, 4.0), (1.0, 0.3, 1000, 0.7), (10.0, 0.1, 5, 0.5)] {
            let brute: f64 = (0..n).map(|k| a0 - i * f64::from(k)).filter(|s| *s >= 0.0).map(|s| glow(s, l)).sum();
            assert!((burst_glow(a0, i, n, l) - brute).abs() < 1e-9, "{a0} {i} {n} {l}: {} != {brute}", burst_glow(a0, i, n, l));
        }
    }

    /// What one engine publishes for its callers' threads is its own: two engines in one process
    /// (tests do this) never read each other's project or world effects.
    #[test]
    fn each_library_publishes_its_own_effects() {
        let mut a = World::default();
        let b = World::default();
        let mut g = SpawnSpec::new(Shape::Group);
        g.name = Some(LIBRARY_GROUP.into());
        a.spawn(g, "t").unwrap();
        let mut s = SpawnSpec::new(Shape::Group);
        s.name = Some("mine".into());
        s.tags.insert(EFFECT_TAG.into());
        s.props = Json::parse(r#"{"vfx_effect": {"emitters": [{"rate": 3}]}}"#).unwrap();
        s.parent = Some(EntityKey::Path(format!("/{LIBRARY_GROUP}")));
        a.spawn(s, "t").unwrap();
        let (mut la, mut lb) = (Library::default(), Library::default());
        la.refresh(&a, 0);
        lb.refresh(&b, 0);
        assert!(la.published.get().is_some_and(|(_, w)| w.contains_key("mine")));
        assert!(lb.published.get().is_some_and(|(_, w)| w.is_empty()), "the other engine's world effect is not this one's");
        assert!(!Arc::ptr_eq(&la.published, &lb.published));
    }

    /// A composition's decal turns with the entity's yaw and stays level: its drawn corners for
    /// an entity turned 90 and 180 degrees (and tilted) lie where the turn puts them, on the
    /// ground plane (review 1 of the look lane: a blood stain always lay along world +Z).
    #[test]
    fn a_composed_decal_turns_with_the_entitys_yaw_and_stays_level() {
        let size = [1.0, 0.4, 3.0];
        let corner = |m: &Mat4| m.transform_point(Vec3::new(0.5, 0.0, 0.5));
        let at = |deg: f32, tilt: f32| {
            let q = specula_core::math::Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), deg.to_radians()) * specula_core::math::Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), tilt.to_radians());
            composite_decal_model(&Mat4::from_trs(Vec3::new(2.0, 0.0, -1.0), q, Vec3::ONE), size)
        };
        let close = |a: Vec3, b: Vec3| (a - b).length() < 1e-4;
        // Unturned: the long side (3 m) along +Z.
        assert!(close(corner(&at(0.0, 0.0)), Vec3::new(2.5, 0.0, 0.5)), "{:?}", corner(&at(0.0, 0.0)));
        // 90 degrees: the long side along +X.
        assert!(close(corner(&at(90.0, 0.0)), Vec3::new(2.0 + 1.5, 0.0, -1.0 - 0.5)), "{:?}", corner(&at(90.0, 0.0)));
        // 180 degrees: mirrored through the origin.
        assert!(close(corner(&at(180.0, 0.0)), Vec3::new(1.5, 0.0, -2.5)), "{:?}", corner(&at(180.0, 0.0)));
        // Tilted 30 degrees: still level (the corner's height is the origin's), still turned.
        let m = at(90.0, 30.0);
        assert!(corner(&m).y.abs() < 1e-4 && close(corner(&m), corner(&at(90.0, 0.0))), "{:?}", corner(&m));
    }

    /// The library's marks as a frame draws them (`Library::composed_decal`, what `build_decals`
    /// draws): the explosion's scorch and blood_hit's stain each draw **one cell** of their 2 x 2
    /// atlas, the cell and its mirror the instance's own from its seed (three seeds, three
    /// different marks), never the whole atlas; and blood_hit's stain turns with the entity's
    /// yaw (the look lane's pictures showed four marks in a grid and a splatter that did not
    /// turn). Gore is on (the project's `style.json`): unset, blood's stain is left out.
    #[test]
    fn the_librarys_marks_draw_one_cell_by_seed_and_turn_with_the_entity() {
        let mut w = World::default();
        w.put_file_raw(crate::effectus::STYLE, Some(crate::project::ProjectFile::new(crate::project::FileKind::Style, Arc::from(r#"{"effects": {"gore": "on"}}"#), 1, Arc::from("t"))), false);
        let mut ids = Vec::new();
        for (effect, yaw, seed) in [("explosion", 0.0, 1), ("explosion", 0.0, 2), ("explosion", 0.0, 3), ("blood_hit", 0.0, 1), ("blood_hit", 0.0, 2), ("blood_hit", 0.0, 3), ("blood_hit", 90.0, 1)] {
            let mut s = SpawnSpec::new(Shape::Group);
            s.name = Some(format!("{effect}_{yaw}_{seed}"));
            s.position = Vec3::new(4.0, 0.0, -2.0);
            s.rotation_deg = Vec3::new(0.0, yaw, 0.0);
            s.vfx = Some(VfxSpec { args: Some(Json::parse(&format!(r#"{{"seed": {seed}}}"#)).unwrap()), ..VfxSpec::new(effect) });
            ids.push((effect, yaw, w.spawn(s, "t").unwrap().id));
        }
        let mut lib = Library::default();
        lib.refresh(&w, 0);
        lib.compose_wanted_now();
        lib.refresh(&w, 0);
        let drawn = |id: u64| {
            let e = w.get(id).unwrap();
            let v = e.vfx.as_ref().unwrap();
            assert!(lib.played(id, v).is_ok(), "{} is composed", e.name);
            lib.composed_decal(e, v).unwrap_or_else(|| panic!("{} carries a mark", e.name))
        };
        for effect in ["explosion", "blood_hit"] {
            let marks: Vec<_> = ids.iter().filter(|(n, yaw, _)| *n == effect && *yaw == 0.0).map(|(_, _, id)| drawn(*id)).collect();
            for (d, uv, _) in &marks {
                // One cell of the 2 x 2 atlas: half the whole rect each way (a mirrored cell runs
                // from right to left).
                assert!(((uv[2] - uv[0]).abs() - (d.uv[2] - d.uv[0]) / 2.0).abs() < 1e-6 && ((uv[3] - uv[1]) - (d.uv[3] - d.uv[1]) / 2.0).abs() < 1e-6, "{effect}: one cell {uv:?} of {:?}", d.uv);
            }
            let cells: BTreeSet<[u32; 4]> = marks.iter().map(|m| m.1.map(f32::to_bits)).collect();
            assert_eq!(cells.len(), 3, "{effect}: three seeds, three marks: {:?}", marks.iter().map(|m| m.1).collect::<Vec<_>>());
        }
        // The stain at yaw 90: the same mark's long side turned from +Z to +X, level.
        let at = |yaw: f32| ids.iter().find(|(n, y, _)| *n == "blood_hit" && *y == yaw).map(|(_, _, id)| drawn(*id)).unwrap();
        let ((d0, uv0, m0), (d90, uv90, m90)) = (at(0.0), at(90.0));
        assert_eq!((d0.size, uv0), (d90.size, uv90), "seed 1 both: the same mark");
        assert!(d0.size[2] != d0.size[0], "a stain longer one way than the other: {:?}", d0.size);
        let along = |m: &Mat4| m.transform_point(Vec3::new(0.0, 0.0, 0.5)) - m.transform_point(Vec3::ZERO);
        let (a0, a90) = (along(&m0), along(&m90));
        assert!(a0.x.abs() < 1e-4 && (a0.z - d0.size[2] / 2.0).abs() < 1e-4, "yaw 0: along +Z {a0:?}");
        assert!(a90.z.abs() < 1e-4 && (a90.x - d0.size[2] / 2.0).abs() < 1e-4 && a90.y.abs() < 1e-4, "yaw 90: along +X {a90:?}");
    }
}
