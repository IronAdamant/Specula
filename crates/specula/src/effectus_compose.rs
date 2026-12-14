//! Composing effects and checking them for flashing, **never on the engine thread**
//! (docs/design/EFFECTUS.md, "Off the engine thread"; AGENTS rule 15).
//!
//! Everything here runs on one of two kinds of thread:
//!
//! - **a worker** of the engine's pool: [`job`], called only from inside an `Engine::offload`
//!   closure (`Engine::compose_effects_later`, `compose_subject_later`), whose answer comes back
//!   to `vfx::Library` on the engine thread;
//! - **an agent's connection thread**: [`on_caller`], called by `ToolHandler::call` before the
//!   call is handed to the engine.
//!
//! `crates/specula/tests/engine_thread_guard.rs` refuses a call to a composing function anywhere
//! else in the engine's code: this file is the one place that composes (and `project_kinds.rs`'s
//! validation of a project file, on the caller's thread).
//!
//! **One store.** What is composed anywhere is kept in one shared store ([`stored`] reads it, the
//! engine thread may read it), so a composition the agent's thread made is found by the engine,
//! and the same inputs give the same composition wherever they were made: only the cost moves.

#[cfg(feature = "agent")]
use crate::effectus::{check, Is};
use crate::effectus::{clean, key, split, Effects, Made, Published, Refusal, Seen, FOLDER};
use specula_core::Json;
use specula_effectus as fx;
#[cfg(feature = "agent")]
use specula_scintilla::check::{self as fxcheck, Limits};
use specula_scintilla::{Effect, Params};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// Compositions the shared store keeps (every world, write and preview); past it the least
/// recently used goes.
pub const MAX_STORED: usize = 512;

/// What an agent's call may compose on its own connection thread before it is handed to the
/// engine: distinct compositions made there (one found in the store costs nothing). The dearest
/// composition measured is about 17 ms, so a call waits at most about a quarter of a second
/// here, on its own thread. Past it, the remaining components are accepted (their names, units
/// and ranges checked by the write) and wait to be composed on a worker, as a module's do.
pub const CALLER_COMPOSE_BUDGET: usize = 16;
/// Distinct (effect, params) flash checks an agent's call makes on its connection thread (each
/// up to about half a millisecond); past it, as above.
pub const CALLER_FLASH_BUDGET: usize = 64;

/// Composes a project effect or table entry now (no store: see [`compose_stored`]), from its
/// composed arguments ([`crate::effectus::Split::composed`]). A world effect's name is not looked
/// for.
pub(crate) fn compose_now(name: &str, composed: Option<&Json>, effects: &Effects) -> Made {
    let c = if let Some(p) = effects.files.get(name) {
        match p {
            Ok(pe) => pe.compose(composed, effects.palette.as_ref()).map_err(|e| Refusal {
                code: "invalid_effect_args",
                field: "vfx.args",
                message: format!("the project effect {FOLDER}/{name}.json does not compose ({})", e.code),
                project_says: Some(clean(&e.to_string())),
            })?,
            Err(e) => return Err(crate::effectus::file_refusal(name, e)),
        }
    } else {
        let found = fx::find(name).map_err(|_| Refusal::new("unknown_effect", "vfx.effect", format!("'vfx.effect': no effect named '{name}' (effectus_list names the entries)")))?;
        let a = fx::Args::parse(&found, composed).map_err(|e| Refusal::new("invalid_effect_args", "vfx.args", format!("'vfx.args': {e}")))?;
        fx::compose(&found, &a, effects.palette.as_ref()).map_err(|e| Refusal::new("invalid_effect_args", "vfx.args", format!("'{name}' does not compose: {e}")))?
    };
    // An effect equal to an old built-in is that built-in (one parse, one flash verdict).
    let effect = match specula_scintilla::library::builtin(c.entry) {
        Some(b) if **b == c.effect => Arc::clone(b),
        _ => Arc::new(c.effect.clone()),
    };
    Ok((effect, Arc::new(c)))
}

/// One composition the store keeps.
struct Stored {
    fingerprint: u64,
    name: String,
    composed: Option<Json>,
    made: Made,
    /// The analytic flash rule's figure for it at its own params (0 when it did not compose).
    rule_hz: f32,
    used: u64,
}

#[derive(Default)]
struct Store {
    by_key: BTreeMap<(u64, u64), Vec<Stored>>,
    len: usize,
    clock: u64,
}

static STORE: Mutex<Store> = Mutex::new(Store { by_key: BTreeMap::new(), len: 0, clock: 0 });

/// The stored composition of a name and its composed arguments under `effects`, if anyone made
/// it: a lookup, never a composition (the engine thread may call it).
pub fn stored(name: &str, composed: Option<&Json>, effects: &Effects) -> Option<Made> {
    stored_with_rule(name, composed, effects).map(|(m, _)| m)
}

/// [`stored`], with what the analytic flash rule said of it where it was composed.
pub fn stored_with_rule(name: &str, composed: Option<&Json>, effects: &Effects) -> Option<(Made, f32)> {
    let mut g = STORE.lock().unwrap_or_else(|p| p.into_inner());
    g.clock += 1;
    let now = g.clock;
    let s = g.by_key.get_mut(&(effects.fingerprint, key(name, composed)))?.iter_mut().find(|s| s.fingerprint == effects.fingerprint && s.name == name && s.composed.as_ref() == composed)?;
    s.used = now;
    Some((s.made.clone(), s.rule_hz))
}

/// The composition of a name and its composed arguments under `effects`: from the store, else
/// composed here (a worker or a caller's thread: see the module's words) and stored. The lock
/// is never held while composing.
pub(crate) fn compose_stored(name: &str, composed: Option<&Json>, effects: &Effects) -> Made {
    compose_stored_with_rule(name, composed, effects).0
}

/// [`compose_stored`], with the analytic flash rule's figure for the composition at its own
/// params (worked out once, where it is composed, and kept with it).
fn compose_stored_with_rule(name: &str, composed: Option<&Json>, effects: &Effects) -> (Made, f32) {
    if let Some(m) = stored_with_rule(name, composed, effects) {
        return m;
    }
    let made = compose_now(name, composed, effects);
    let rule_hz = made.as_ref().map_or(0.0, |(e, _)| specula_scintilla::flash::flash(e, &Params::default()).hz);
    let mut g = STORE.lock().unwrap_or_else(|p| p.into_inner());
    let k = (effects.fingerprint, key(name, composed));
    if g.by_key.get(&k).is_some_and(|v| v.iter().any(|s| s.fingerprint == effects.fingerprint && s.name == name && s.composed.as_ref() == composed)) {
        return (made, rule_hz);
    }
    if g.len >= MAX_STORED {
        // The least recently used goes (then the lowest key): never all at once.
        let oldest = g.by_key.iter().flat_map(|(k, v)| v.iter().enumerate().map(move |(i, s)| (s.used, *k, i))).min();
        if let Some((_, ok, i)) = oldest {
            let v = g.by_key.get_mut(&ok).expect("found");
            v.remove(i);
            if v.is_empty() {
                g.by_key.remove(&ok);
            }
            g.len -= 1;
        }
    }
    g.clock += 1;
    let used = g.clock;
    g.by_key.entry(k).or_default().push(Stored { fingerprint: effects.fingerprint, name: name.to_owned(), composed: composed.cloned(), made: made.clone(), rule_hz, used });
    g.len += 1;
    (made, rule_hz)
}

/// **A worker's job** (only ever inside an `Engine::offload` closure): one composition, and the
/// analytic flash rule's figure for it at its own params (a property reported with it, never a
/// gate: the lead, 2026-11-25).
pub(crate) fn job(name: &str, composed: Option<&Json>, effects: &Effects) -> (Made, f32) {
    compose_stored_with_rule(name, composed, effects)
}

/// Distinct measured checks the callers' threads remember (by the effect's content, its params,
/// the exposure and its asset textures' files); past it the least recently used goes.
pub const MAX_MEASURED_KEPT: usize = 1024;

/// The work an agent's call may spend on measured flash checks on its own connection thread (the
/// sum of the checks' estimates; each is at most `pictura::MAX_WORK`, about two seconds of a
/// laptop's core): about four seconds a call at most. Past it, the remaining components are
/// written with the analytic rule only, and the answer says how many (`effects_unmeasured`).
pub const CALLER_MEASURE_WORK: u64 = 2 * specula_scintilla::pictura::MAX_WORK;

/// A measured check remembered: what it was given, and what it said.
type MeasuredKey = (u64, [u32; 9], u32, u64);

#[derive(Default)]
struct MeasuredStore {
    clock: u64,
    by_key: BTreeMap<MeasuredKey, (u64, Result<Json, crate::world::WorldError>)>,
}

/// The callers' threads' memory of measured checks (never the engine thread's: nothing in the
/// engine's loop reads it, and no write, frame or capture waits on it).
static MEASURED: Mutex<MeasuredStore> = Mutex::new(MeasuredStore { clock: 0, by_key: BTreeMap::new() });

/// What [`caller_flash`] did with one component.
pub(crate) enum Flashed {
    /// Measured (or remembered), and it passes: what it measured.
    Passed(Json),
    /// Past the call's measuring budget: only the analytic rule was held.
    Unmeasured,
}

/// FNV-1a over the effect's canonical JSON: its content, whatever its name.
fn content_hash(effect: &Effect) -> u64 {
    effect.to_json().to_string().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// The files of an effect's asset textures as they are now (their paths, sizes and times): a
/// remembered check is measured again when one changed.
fn assets_stamp(effect: &Effect, seen: &Seen) -> u64 {
    let mut h = specula_core::hash::StableHasher::with_seed(0xF1A5);
    for e in &effect.emitters {
        if let specula_scintilla::effect::TextureRef::Asset(p) = &e.texture {
            h.write_str(p);
            if let Some(m) = seen.assets.as_ref().and_then(|a| std::fs::metadata(a.join(p)).ok()) {
                h.write_u64(m.len());
                h.write_u64(m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64));
            }
        }
    }
    h.finish()
}

/// An asset texture's pixels as the engine would load it (sRGB colour), read on the caller's
/// thread from the engine's assets folder.
fn asset_image(seen: &Seen, path: &str) -> Option<specula_scintilla::textures::Image> {
    let file = seen.assets.as_ref()?.join(path);
    let img = crate::vfx::decode_png(path, &file).ok()?;
    Some(specula_scintilla::textures::Image { width: img.width, height: img.height, pixels: img.rgba, srgb: true, grid: [1, 1] })
}

/// **The measured flash check, on an agent's own connection thread and nowhere else** (the lead,
/// 2026-11-25: "the flash check is an author's tool; the governor is the guarantee"): `effect`
/// (named `name` in the answer) played with `params`, first by the analytic rule (cheap), then
/// drawn on the CPU at the reference view and scored with the flash watch's own measure
/// (`specula_scintilla::pictura`): **one instance, still, at 3 m, at the world's exposure, with
/// its asset textures' own pixels**. Refuses (`photosensitive` with the measured figures, or
/// `flash_unverified` with the estimate and the ceiling) what flashes there. It says nothing of
/// several instances, a near camera, scale, bloom or motion: only the governor (stage 1c, not built
/// `work_left`: the call's measuring budget ([`CALLER_MEASURE_WORK`]), charged by the actual work
/// done (`m.work`), never by an upfront estimate (F2).
pub(crate) fn caller_flash(name: &str, effect: &Effect, params: &Params, seen: &Seen, work_left: &mut u64) -> Result<Flashed, crate::world::WorldError> {
    use specula_scintilla::pictura;
    #[cfg(test)]
    tests::CHECKED_HERE.with(|c| c.set(c.get() + 1));
    let params = Params { seed: 0, ..*params };
    let hz = specula_scintilla::flash::flash(effect, &params).hz;
    if hz > specula_scintilla::effect::MAX_FLASH_HZ {
        return Err(photosensitive(name, hz));
    }
    let key = (content_hash(effect), crate::vfx::params_key(&params), seen.exposure.to_bits(), assets_stamp(effect, seen));
    {
        let mut g = MEASURED.lock().unwrap_or_else(|p| p.into_inner());
        g.clock += 1;
        let now = g.clock;
        if let Some((used, r)) = g.by_key.get_mut(&key) {
            *used = now;
            return r.clone().map(Flashed::Passed).map_err(|e| renamed(e, name));
        }
    }
    if *work_left == 0 {
        return Ok(Flashed::Unmeasured);
    }
    let call_limited = *work_left < pictura::MAX_WORK;
    let opts = pictura::Options { max_work: (*work_left).min(pictura::MAX_WORK), ..pictura::Options::default() };
    let asset = |p: &str| asset_image(seen, p);
    let scene = pictura::Scene { exposure: seen.exposure, asset: Some(&asset) };
    let m = pictura::measure_in(effect, &params, &opts, &scene);
    *work_left = work_left.saturating_sub(m.work);
    if call_limited && m.unverified.is_some() && m.work > opts.max_work {
        return Ok(Flashed::Unmeasured);
    }
    let r = measured_answer(name, &m);
    let mut g = MEASURED.lock().unwrap_or_else(|p| p.into_inner());
    if g.by_key.len() >= MAX_MEASURED_KEPT {
        if let Some(oldest) = g.by_key.iter().min_by_key(|(k, (u, _))| (*u, **k)).map(|(k, _)| *k) {
            g.by_key.remove(&oldest);
        }
    }
    g.clock += 1;
    let now = g.clock;
    g.by_key.insert(key, (now, r.clone()));
    r.map(Flashed::Passed)
}

/// A remembered refusal in this call's name.
fn renamed(mut e: crate::world::WorldError, name: &str) -> crate::world::WorldError {
    for (k, v) in &mut e.details {
        if *k == "effect" {
            *v = Json::from(name);
        }
    }
    e
}

/// What one instance measured says, as an answer: what was measured (one instance, the view,
/// the exposure) and, refused, the figures.
fn measured_answer(name: &str, m: &specula_scintilla::pictura::Measured) -> Result<Json, crate::world::WorldError> {
    use specula_scintilla::pictura;
    let pct = |a: f32| (f64::from(a) * 1000.0).round() / 10.0;
    let what = format!(
        "one instance, still, scale 1, {} m away ({} degrees, {}x{}), exposure {}; not several instances, a nearer camera, bloom or motion",
        pictura::EYE_DISTANCE,
        pictura::FOV_Y_DEG,
        pictura::WIDTH,
        pictura::HEIGHT,
        (f64::from(m.exposure) * 1000.0).round() / 1000.0
    );
    if let Some(u) = &m.unverified {
        return Err(crate::world::WorldError::new("flash_unverified", format!("'{name}': its flashing could not be measured: {u}"))
            .with("effect", name)
            .with("field", "vfx")
            .with("work", m.work)
            .with("max_work", pictura::MAX_WORK)
            .with("measured", what));
    }
    let worst_area = m.any_area;
    if !m.ok() {
        return Err(crate::world::WorldError::new(
            "photosensitive",
            format!("'{name}': {}: more than 3 flashes a second over that much of the view can trigger photosensitive seizures (WCAG 2.3.1); slow its bursts, streams or reshapes, make it smaller or dimmer, or lower params.rate, size, alpha or intensity", m.describe()),
        )
        .with("effect", name)
        .with("field", "vfx")
        .with("flashes", m.flashes.max(m.red_flashes))
        .with("area_pct", pct(worst_area))
        .with("limit_area_pct", pct(specula_scintilla::vigil::AREA))
        .with("at_s", (m.at_s * 100.0).round() / 100.0)
        .with("view", m.view)
        .with("background", m.background)
        .with("exposure", f64::from(m.exposure))
        .with("measured", what));
    }
    Ok(Json::obj([
        ("ok", Json::from(true)),
        ("flashes", Json::from(m.flashes.max(m.red_flashes))),
        ("area_pct", Json::from(pct(worst_area))),
        ("limit_area_pct", Json::from(pct(specula_scintilla::vigil::AREA))),
        ("exposure", Json::from(f64::from(m.exposure))),
        ("work", Json::from(m.work)),
        ("measured", Json::from(what)),
    ]))
}

/// `flash_measured` of an answer: what [`caller_flash`] said, as data (`ok` false when refused).
pub(crate) fn flash_json(r: Result<Flashed, crate::world::WorldError>) -> Json {
    match r {
        Ok(Flashed::Passed(j)) => j,
        Ok(Flashed::Unmeasured) => Json::obj([("ok", Json::Null), ("measured", Json::from(false)), ("why", Json::from("past this call's measuring budget: held by the analytic rule only"))]),
        Err(e) => {
            let mut j = e.to_json();
            j.set("ok", Json::from(false));
            // The same field an unmeasured answer names its reason by (`vfx_tools::unmeasured_json`).
            j.set("code", Json::from(e.code));
            j
        }
    }
}

/// `effectus_get`'s `flash_measured`, on the agent's connection thread: the entry composed with
/// its arguments in the project's palette (into the shared store), through [`caller_flash`] at its
/// default params.
pub(crate) fn entry_flash(name: &str, args: Option<&Json>, published: &Published) -> Json {
    let fx = published.effects().unwrap_or_default();
    let mut work = CALLER_MEASURE_WORK;
    match compose_stored(name, split(args).composed.as_ref(), &fx) {
        Ok((e, _)) => flash_json(caller_flash(name, &e, &Params::default(), &published.seen(), &mut work)),
        Err(r) => Json::obj([("ok", Json::Null), ("measured", Json::from(false)), ("why", Json::from(r.message))]),
    }
}

/// What a write's component plays, as the caller's thread sees it.
struct Spec<'a> {
    op: Option<usize>,
    effect: &'a str,
    args: Option<&'a Json>,
    params: &'a Params,
}

/// A tool subject's effect as the caller's thread can have it: an inline definition, or an entry
/// or project effect by name (composed here into the shared store), or a world effect by name.
/// `None`: an entity's (its component is the engine's to read), or a name that does not compose
/// (the engine says why).
#[cfg(feature = "agent")]
fn subject_effect(subject: &crate::vfx_tools::Subject, fx: &Arc<Effects>, world: &crate::effectus::WorldEffects) -> Option<(String, Arc<Effect>)> {
    use crate::vfx_tools::Subject;
    match subject {
        Subject::Inline(e) => Some(("definition".to_owned(), Arc::new((**e).clone()))),
        Subject::Name(n, a) => match check(n, a.as_ref(), fx, |x| world.contains_key(x)) {
            Ok(Is::World) => world.get(n).map(|e| (n.clone(), Arc::clone(e))),
            Ok(Is::Composable) => compose_stored(n, split(a.as_ref()).composed.as_ref(), fx).ok().map(|(e, _)| (n.clone(), e)),
            Err(_) => None,
        },
        Subject::Entity(_) => None,
    }
}

/// **On the calling agent's own connection thread**, before the engine sees the call: composes
/// and checks for flashing what a spawn, a set, each op of a batch (in order), a preview's or a
/// check's subject plays, into the shared store, so the engine thread finds it composed; up to
/// [`CALLER_COMPOSE_BUDGET`] compositions, [`CALLER_FLASH_BUDGET`] flash checks and
/// [`CALLER_MEASURE_WORK`] of measuring a call, past which the rest are written with names,
/// units, ranges and the analytic rule only (composed on a worker; drawn once composed). Refuses
/// (`Err`, the answer as the write policy words it) a component whose composition fails or that
/// flashes at the reference view ([`caller_flash`]), and an effect `vfx_set` writes that does. A
/// check's and a preview's subject is measured here and the result handed to the engine in the
/// call (`flash_measured` of the answer). `Ok(Some(note))`: what the answer adds
/// (`effect_note`): an overdraw past vfx_check's error at its reference view, the gore setting's
/// words, and for a batch, or a call past a budget, how many were checked and how many were not.
#[cfg(feature = "agent")]
pub(crate) fn on_caller(command: &mut crate::tools::Command, published: &Published) -> Result<Option<Json>, crate::world::WorldError> {
    use crate::tools::Command;
    use crate::vfx_tools::VfxCall;
    use crate::world::Op;
    let seen = published.seen();
    let mut work_left = CALLER_MEASURE_WORK;
    // An effect vfx_set writes: measured at its default params.
    if let Command::Vfx(VfxCall::Set { name, effect: Some(e), .. }) = command {
        caller_flash(name, e, &Params::default(), &seen, &mut work_left)?;
        return Ok(None);
    }
    let Some((fx, world)) = published.get() else { return Ok(None) };
    let mut specs: Vec<Spec> = Vec::new();
    let mut batch = false;
    let entity_check = matches!(command, Command::Vfx(VfxCall::Check { subject: crate::vfx_tools::Subject::Entity(_), .. }));
    match command {
        Command::Vfx(VfxCall::Preview { subject, params, measured, .. } | VfxCall::Check { subject, params, measured, .. }) => {
            // A subject is composed and measured here; its other faults are the engine's to say.
            if let Some((name, effect)) = subject_effect(subject, &fx, &world) {
                let p = params.unwrap_or_default();
                *measured = Some(flash_json(caller_flash(&name, &effect, &p, &seen, &mut work_left)));
            } else if entity_check {
                // An entity's component is the engine's to read: measured on this thread after
                // its answer (`vfx_tools::finish_entity_check`).
                *measured = Some(crate::vfx_tools::entity_marker());
            }
            return Ok(None);
        }
        Command::Spawn(s) => specs.extend(s.vfx.as_ref().map(|v| Spec { op: None, effect: &v.effect, args: v.args.as_ref(), params: &v.params })),
        Command::Set(_, u) => specs.extend(u.vfx.as_ref().and_then(Option::as_ref).map(|v| Spec { op: None, effect: &v.effect, args: v.args.as_ref(), params: &v.params })),
        Command::Batch(ops) => {
            batch = true;
            for (i, op) in ops.iter().enumerate() {
                let v = match op {
                    Op::Spawn(s) => s.vfx.as_ref(),
                    Op::Set(_, u) => u.vfx.as_ref().and_then(Option::as_ref),
                    Op::Delete(..) => None,
                };
                specs.extend(v.map(|v| Spec { op: Some(i), effect: &v.effect, args: v.args.as_ref(), params: &v.params }));
            }
        }
        _ => return Ok(None),
    }
    if specs.is_empty() {
        return Ok(None);
    }
    let none = crate::vfx::params_key(&Params::default());
    let (mut composed_here, mut flash_here) = (0usize, 0usize);
    let (mut checked, mut waiting, mut unmeasured) = (0usize, 0usize, 0usize);
    // (key, params) checked in this call.
    let mut seen_keys: Vec<(u64, [u32; 9])> = Vec::new();
    let mut note = Json::obj(Vec::<(&str, Json)>::new());
    for s in &specs {
        let at = |e: crate::world::WorldError| match s.op {
            Some(i) => e.with("op", i),
            None => e,
        };
        // A name the project, the world or the table does not hold, or arguments out of their
        // ranges: the write refuses it in the engine's words.
        let Ok(is) = check(s.effect, s.args, &fx, |x| world.contains_key(x)) else { continue };
        let pk = crate::vfx::params_key(s.params);
        // A library entry is exempt from measuring **only when every argument is its own** and
        // the project colours none of its roles (the lead, 2026-11-28): the library's own tests
        // hold every entry at its defaults (and only there). Any argument given (a colour above
        // all, but also a size, a height, `night`) or a palette's or gore's colour is measured
        // here, and remembered ([`caller_flash`]).
        let (effect, composite, k, at_defaults) = match is {
            Is::World => match world.get(s.effect) {
                Some(e) => (Arc::clone(e), None, key(s.effect, None) ^ 1, false),
                None => continue,
            },
            Is::Composable => {
                let composed = split(s.args).composed;
                let made = match stored(s.effect, composed.as_ref(), &fx) {
                    Some(m) => m,
                    None if composed_here < CALLER_COMPOSE_BUDGET => {
                        composed_here += 1;
                        compose_stored(s.effect, composed.as_ref(), &fx)
                    }
                    None => {
                        waiting += 1;
                        continue;
                    }
                };
                match made {
                    Ok((e, c)) => {
                        let own = !fx.files.contains_key(s.effect) && at_library_defaults(s.effect, composed.as_ref(), &fx);
                        (e, Some(c), key(s.effect, composed.as_ref()), own)
                    }
                    Err(r) => return Err(at(r.to_world_error())),
                }
            }
        };
        if (pk != none || !at_defaults) && !seen_keys.contains(&(k, pk)) {
            if flash_here >= CALLER_FLASH_BUDGET {
                waiting += 1;
                continue;
            }
            flash_here += 1;
            seen_keys.push((k, pk));
            match caller_flash(s.effect, &effect, s.params, &seen, &mut work_left).map_err(at)? {
                Flashed::Passed(_) => {}
                Flashed::Unmeasured => unmeasured += 1,
            }
        }
        checked += 1;
        // The first component's notes (a batch's would repeat for every op).
        if checked == 1 {
            let params = Params { seed: 0, ..*s.params };
            if let Some(over) = fxcheck::check(&effect, &params, &Limits::default(), None).into_iter().find(|c| c.check == "overdraw" && !c.ok) {
                note.set("check", Json::from("overdraw"));
                note.set("fill_screens", Json::from((over.value * 100.0).round() / 100.0));
                note.set("limit", Json::from((over.limit * 100.0).round() / 100.0));
                note.set(
                    "note",
                    Json::from(format!(
                        "accepted and drawn, but about {:.1} screens of particle pixels at 8 m is past vfx_check's overdraw error ({:.1}): the frame's fill cap thins its particles; a smaller size or rate looks as meant",
                        over.value, over.limit
                    )),
                );
            }
        }
        // The project has not chosen its gore setting: the engine's fixed words, never a question
        // of its own to a person (the agent asks the project's owner, or goes on with the safe form).
        if let Some(c) = &composite {
            for (k, v) in Effects::gore_lines(c).into_iter().flatten() {
                note.set(k, v);
            }
        }
    }
    if batch || waiting > 0 || unmeasured > 0 {
        note.set("effects_checked", Json::from(checked));
        note.set("effects_waiting", Json::from(waiting));
        if unmeasured > 0 {
            note.set("effects_unmeasured", Json::from(unmeasured));
        }
        if waiting > 0 || unmeasured > 0 {
            note.set(
                "effects_note",
                Json::from(format!(
                    "{checked} components were composed and checked before the write ({unmeasured} of them by the analytic flash rule only, past this call's measuring budget); {waiting} past this call's budget ({CALLER_COMPOSE_BUDGET} compositions, {CALLER_FLASH_BUDGET} flash checks) are written checked for names, units and ranges only and composed on the engine's workers, each drawn once its composition is back (vfx_check measures one)"
                )),
            );
        }
    }
    Ok(note.as_object().is_some_and(|o| !o.is_empty()).then_some(note))
}

/// Whether a library entry is asked for exactly as the library's own tests hold it: every argument
/// its own (given or not), and no role coloured by the project's palette or its gore setting.
fn at_library_defaults(name: &str, composed: Option<&Json>, fx: &Effects) -> bool {
    let Ok(found) = fx::find(name) else { return false };
    let own = fx::Args::defaults(&found);
    let args_own = match composed {
        None => true,
        Some(c) => fx::Args::parse(&found, Some(c)).is_ok_and(|a| a.to_json() == own.to_json()),
    };
    let coloured = fx.palette.as_ref().is_some_and(|p| found.entry.roles.iter().any(|r| p.role(found.entry.family, r.name).is_some()) || (matches!(p.gore, fx::Gore::Recoloured(_)) && !fx::gore_parts(found.entry.name).is_empty()));
    args_own && !coloured
}

/// The refusal of params that flash, in the write policy's words, with the measured figure.
pub(crate) fn photosensitive(effect: &str, hz: f32) -> crate::world::WorldError {
    crate::world::WorldError::new(
        "photosensitive",
        format!(
            "'{effect}' played with these params flashes {:.1} times a second, more than {}: that can trigger photosensitive seizures (WCAG 2.3.1); lower params.rate, size, alpha or intensity",
            hz,
            specula_scintilla::effect::MAX_FLASH_HZ
        ),
    )
    .with("field", "vfx.params")
    .with("flash_hz", (f64::from(hz) * 100.0).round() / 100.0)
    .with("limit_hz", f64::from(specula_scintilla::effect::MAX_FLASH_HZ))
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        /// Flash checks [`caller_flash`] began on this thread (each test has its own thread).
        pub(super) static CHECKED_HERE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }

    /// What a call composes on its own thread is bounded: a batch of more distinct compositions
    /// than the budget composes the budget's worth here, says how many wait, and the store holds
    /// exactly those.
    #[test]
    fn a_callers_batch_composes_up_to_its_budget_and_says_how_many_wait() {
        let published = Published::default();
        published.set(Arc::new(Effects::default()), Arc::new(BTreeMap::new()));
        let mut ops = Vec::new();
        for i in 0..40 {
            let mut s = crate::world::SpawnSpec::new(crate::world::Shape::Group);
            // Arguments no other test composes (the store is shared by every test in the process).
            s.vfx = Some(specula_scintilla::VfxSpec { args: Some(Json::parse(&format!(r#"{{"radius": {}}}"#, 0.0613 + f64::from(i) * 0.0007)).unwrap()), ..specula_scintilla::VfxSpec::new("fire") });
            ops.push(crate::world::Op::Spawn(s));
        }
        let note = on_caller(&mut crate::tools::Command::Batch(ops), &published).unwrap().expect("a batch says what it checked");
        assert_eq!(note.get("effects_checked").and_then(Json::as_u64), Some(CALLER_COMPOSE_BUDGET as u64), "{note}");
        assert_eq!(note.get("effects_waiting").and_then(Json::as_u64), Some(40 - CALLER_COMPOSE_BUDGET as u64), "{note}");
        let fx = Effects::default();
        let made = (0..40).filter(|i| stored("fire", split(Some(&Json::parse(&format!(r#"{{"radius": {}}}"#, 0.0613 + f64::from(*i) * 0.0007)).unwrap())).composed.as_ref(), &fx).is_some()).count();
        assert_eq!(made, CALLER_COMPOSE_BUDGET, "only the budget's worth was composed on the caller's thread");
    }

    /// An agent's own call is refused on its thread when its params flash, for a spawn and for
    /// an op of a batch (naming the op), with the measured figure and the limit.
    #[test]
    fn a_callers_flashing_params_are_refused_on_its_own_thread() {
        let published = Published::default();
        let glow = Effect::parse(&Json::parse(r##"{"emitters": [{"rate": 2, "lifetime": 0.3, "size": 0.2, "color": "#ffffff", "emissive": 4}]}"##).unwrap()).unwrap();
        let mut world = BTreeMap::new();
        world.insert("glow".to_owned(), Arc::new(glow));
        published.set(Arc::new(Effects::default()), Arc::new(world));
        let loud = || {
            let mut s = crate::world::SpawnSpec::new(crate::world::Shape::Group);
            let mut v = specula_scintilla::VfxSpec::new("glow");
            (v.params.rate, v.params.size) = (4.0, 20.0);
            s.vfx = Some(v);
            s
        };
        let e = on_caller(&mut crate::tools::Command::Spawn(loud()), &published).unwrap_err();
        assert_eq!(e.code, "photosensitive");
        let j = e.to_json();
        assert!(j.get("flash_hz").and_then(Json::as_f64).is_some_and(|h| h > 3.0) && j.get("limit_hz").and_then(Json::as_f64) == Some(3.0), "{j}");
        let calm = crate::world::SpawnSpec::new(crate::world::Shape::Group);
        let e = on_caller(&mut crate::tools::Command::Batch(vec![crate::world::Op::Spawn(calm), crate::world::Op::Spawn(loud())]), &published).unwrap_err();
        assert_eq!(e.to_json().get("op").and_then(Json::as_u64), Some(1));
    }

    /// The measured flash check runs on the caller's thread, at the world's exposure as the engine
    /// published it, and says what it measured: a dim pop four times a second (which the analytic
    /// rule passes) is accepted by vfx_set at exposure 1 and refused at 8, with the exposure in
    /// the refusal; a check's subject carries its result into the call (review 2 of the particle
    /// lane, finding 5).
    #[test]
    fn the_measured_check_runs_on_the_callers_thread_at_the_worlds_exposure() {
        use crate::vfx_tools::{Subject, VfxCall};
        let dim = Effect::parse(&Json::parse(r##"{"emitters": [{"bursts": [{"count": 1, "cycles": 0, "interval": 0.25}], "lifetime": 0.1, "size": 2.5, "color": "#2a2a2a", "texture": "soft", "blend": "additive"}]}"##).unwrap()).unwrap();
        let published = Published::default();
        published.set(Arc::new(Effects::default()), Arc::new(BTreeMap::new()));
        let set = |p: &Published| on_caller(&mut crate::tools::Command::Vfx(VfxCall::Set { name: "dim".into(), effect: Some(Box::new(dim.clone())), expect_version: None }), p);
        assert!(set(&published).is_ok(), "passes at exposure 1");
        published.set_exposure(8.0);
        let e = set(&published).unwrap_err();
        assert_eq!(e.code, "photosensitive");
        let j = e.to_json();
        assert_eq!(j.get("exposure").and_then(Json::as_f64), Some(8.0), "{j}");
        assert!(j.get("measured").and_then(Json::as_str).is_some_and(|m| m.contains("one instance") && m.contains("exposure 8")), "{j}");
        let mut check = crate::tools::Command::Vfx(VfxCall::Check { subject: Subject::Inline(Box::new(dim.clone())), params: None, palette: Vec::new(), measured: None });
        assert!(on_caller(&mut check, &published).unwrap().is_none());
        let crate::tools::Command::Vfx(VfxCall::Check { measured: Some(m), .. }) = check else { panic!("measured on the caller's thread") };
        assert_eq!(m.get("ok").and_then(Json::as_bool), Some(false), "{m}");
    }

    /// An entry is exempt from the caller's measured check **only when every argument is its own**
    /// (the lead, 2026-11-28; review 2 of the look lane: a fire with a blue flame, or a brazier
    /// whose core is one step off, was never measured at an agent's spawn): the review's colours
    /// are measured at a spawn and pass at the entries' own numbers, and at the review's numbers
    /// measure exactly as the library's own colours do there; a composition that does flash (a campfire whose flame the caller made pure red,
    /// at size 10: the library blames the flame) is refused at a spawn and at `vfx_set` with the
    /// code and the measured figure; and the same entry at its own arguments, given or not, is
    /// not measured at all.
    #[test]
    fn an_entry_is_measured_at_an_agents_spawn_unless_every_argument_is_its_own() {
        use crate::vfx_tools::{Subject, VfxCall};
        let published = Published::default();
        published.set(Arc::new(Effects::default()), Arc::new(BTreeMap::new()));
        let spawn = |effect: &str, args: Option<&str>| {
            let mut s = crate::world::SpawnSpec::new(crate::world::Shape::Group);
            s.vfx = Some(specula_scintilla::VfxSpec { args: args.map(|a| Json::parse(a).unwrap()), ..specula_scintilla::VfxSpec::new(effect) });
            crate::tools::Command::Spawn(s)
        };
        let checked = || CHECKED_HERE.with(std::cell::Cell::get);
        // At its own arguments (none given, or each given as its own): not measured.
        let before = checked();
        on_caller(&mut spawn("fire", None), &published).unwrap();
        on_caller(&mut spawn("fire", Some(r##"{"radius": 0.16, "flame": "#ff902a", "seed": 4}"##)), &published).unwrap();
        assert_eq!(checked(), before, "an entry at its own arguments is the library's tests' to hold");
        // The review's colours: measured at the spawn. At the entries' own numbers they pass.
        let measured = |name: &str, args: &str| -> Result<(), Json> {
            let before = checked();
            let r = on_caller(&mut spawn(name, Some(args)), &published).map(|_| ()).map_err(|e| e.to_json());
            assert_eq!(checked(), before + 1, "{name} {args} is measured at an agent's spawn");
            r
        };
        for (name, args) in [("fire", r##"{"flame": "#0000ff"}"##), ("brazier", r##"{"core": "#ffe6b1"}"##)] {
            measured(name, args).unwrap_or_else(|e| panic!("{name} {args}: {e}"));
            let mut check = crate::tools::Command::Vfx(VfxCall::Check { subject: Subject::Name(name.into(), Some(Json::parse(args).unwrap())), params: None, palette: Vec::new(), measured: None });
            on_caller(&mut check, &published).unwrap();
            let crate::tools::Command::Vfx(VfxCall::Check { measured: Some(m), .. }) = check else { panic!("measured") };
            assert_eq!(m.get("ok").and_then(Json::as_bool), Some(true), "{name} {args}: {m}");
            // Accepted by the measured check under its area (the fire's own colours too make a
            // few cells flash eight times a second, over 0.5% to 0.7% of the view), and at most
            // one flash a second by the crate's own measure of the whole effect.
            assert!(m.get("area_pct").and_then(Json::as_f64).zip(m.get("limit_area_pct").and_then(Json::as_f64)).is_some_and(|(a, l)| a < l), "{name} {args}: {m}");
            let f = fx::find(name).unwrap();
            let c = fx::compose(&f, &fx::Args::parse(&f, Some(&Json::parse(args).unwrap())).unwrap(), None).unwrap();
            assert!(fx::Cost::of(&c).flash_hz <= 1.0, "{name} {args}: {} flashes a second by the crate's measure", fx::Cost::of(&c).flash_hz);
        }
        // At the review's own numbers (a 3 cm fire drawn ten times as large) the library's own
        // colours flash under the measured check (the corners left to the next round), and so do
        // the review's colours there: each is refused at the spawn, with the code and the measured
        // figure. The figures of the two are not the same and need not be: a blue flame is another
        // composition, so its worst frame is over another background (fire: 2.8% over white not
        // tone-mapped at its own colours, 2.9% over white tone-mapped with the blue flame). The
        // measure itself is deterministic: one effect at one exposure measures the same twice.
        let numbers = [("fire", r##""radius": 0.03, "size": 4.65, "intensity": 0.53, "flicker": 0.6, "smoke": 0.87, "embers": 0.5"##, r##""flame": "#0000ff""##), ("brazier", r##""radius": 0.03, "height": 2.49, "size": 9.44, "intensity": 2.85"##, r##""core": "#ffe6b1""##)];
        for (name, nums, colour) in numbers {
            for args in [format!("{{{nums}}}"), format!("{{{nums}, {colour}}}")] {
                let j = measured(name, &args).unwrap_err();
                let num = |k: &str| j.get(k).and_then(Json::as_f64).unwrap_or_else(|| panic!("{name} {args}: no {k}: {j}"));
                assert_eq!(j.get("error").and_then(Json::as_str), Some("photosensitive"), "{name} {args}: {j}");
                assert!(num("flashes") > 3.0 && num("area_pct") >= num("limit_area_pct") && num("limit_area_pct") == 2.8 && num("exposure") == 1.0 && num("at_s") >= 0.0, "{name} {args}: {j}");
                assert!(["view", "background", "measured"].iter().all(|k| j.get(k).and_then(Json::as_str).is_some_and(|s| !s.is_empty())), "{name} {args}: {j}");
                let f = fx::find(name).unwrap();
                let c = fx::compose(&f, &fx::Args::parse(&f, Some(&Json::parse(&args).unwrap())).unwrap(), None).unwrap();
                let opts = specula_scintilla::pictura::Options::default();
                let (a, b) = (specula_scintilla::pictura::measure_with(&c.effect, &Params::default(), &opts), specula_scintilla::pictura::measure_with(&c.effect, &Params::default(), &opts));
                assert_eq!(a, b, "{name} {args}: the measure is deterministic");
            }
        }
        // A caller's red that flashes: refused at a spawn and at a set, with the measured figure.
        let red = r##"{"radius": 0.35, "smoke": 0.3, "embers": 0.3, "flame": "#ff0000", "size": 10}"##;
        // Its figure is the analytic rule's (`flash_hz`) or the measured check's (`flashes` over
        // `area_pct`), whichever refused it first; or, since the check draws what the engine draws
        // (its estimate no longer held to a fill the frame does not keep, 2026-11-28), the
        // estimate over the check's ceiling that made it unmeasurable (57 M against 55 M here).
        let refused_with_figure = |e: &crate::world::WorldError| {
            let j = e.to_json();
            let n = |k: &str| j.get(k).and_then(Json::as_f64);
            let flashes = e.code == "photosensitive" && (n("flash_hz").is_some_and(|h| h > 3.0) || (n("flashes").is_some_and(|h| h > 3.0) && n("area_pct") >= n("limit_area_pct")));
            let unmeasurable = e.code == "flash_unverified" && n("work") > n("max_work");
            assert!(flashes || unmeasurable, "{j}");
        };
        refused_with_figure(&on_caller(&mut spawn("campfire", Some(red)), &published).unwrap_err());
        let f = fx::find("campfire").unwrap();
        let c = fx::compose(&f, &fx::Args::parse(&f, Some(&Json::parse(red).unwrap())).unwrap(), None).unwrap();
        if fx::Cost::of(&c).flash_hz > 3.0 {
            assert!(c.notes.iter().any(|n| n.starts_with(fx::RED_GIVEN) && n.contains("given: flame #ff0000")), "the library blames the flame: {:?}", c.notes);
        }
        refused_with_figure(&on_caller(&mut crate::tools::Command::Vfx(VfxCall::Set { name: "red_campfire".into(), effect: Some(Box::new(c.effect)), expect_version: None }), &published).unwrap_err());
    }

    /// F2: `caller_flash` charges `work_left` by the actual work done (`m.work`), never by an
    /// upfront estimate, and returns `Flashed::Unmeasured` once the call budget runs out.
    #[test]
    fn caller_flash_charges_actual_work_done_not_estimate() {
        let steady = Effect::parse(&Json::parse(r##"{"emitters": [{"rate": 17, "lifetime": 0.9, "size": 0.37, "emissive": 1.3, "color": "#aabbcc", "alpha": [[0, 0], [0.4, 0.8], [1, 0]]}]}"##).unwrap()).unwrap();
        let seen = Seen { exposure: 1.0, assets: None };
        let start_budget = CALLER_MEASURE_WORK;
        let mut left = start_budget;
        let Flashed::Passed(j) = caller_flash("steady_f2_test", &steady, &Params::default(), &seen, &mut left).unwrap() else {
            panic!("steady effect must be measured");
        };
        let work = j.get("work").and_then(Json::as_u64).expect("work reported");
        assert!(work > 0, "actual work must be positive");
        assert_eq!(start_budget - left, work, "work_left must decrease by exact m.work, not estimate");
        // With zero budget left, a fresh effect is returned Unmeasured instead of running.
        let other = Effect::parse(&Json::parse(r##"{"emitters": [{"rate": 19, "lifetime": 0.8, "size": 0.41, "emissive": 1.1, "color": "#ccddee", "alpha": [[0, 0], [0.4, 0.7], [1, 0]]}]}"##).unwrap()).unwrap();
        let mut zero = 0u64;
        assert!(matches!(caller_flash("steady_f2_zero", &other, &Params::default(), &seen, &mut zero).unwrap(), Flashed::Unmeasured));
        // A tiny budget below the effect's actual work stops cleanly as Unmeasured (never refused as flash_unverified).
        let mut tiny = 10_000u64;
        assert!(matches!(caller_flash("steady_f2_tiny", &other, &Params::default(), &seen, &mut tiny).unwrap(), Flashed::Unmeasured));
        assert_eq!(tiny, 0, "tiny budget spent down to 0 by actual work");
    }
}
