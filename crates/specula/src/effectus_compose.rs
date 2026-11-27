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

use crate::effectus::{check, clean, key, split, Effects, Is, Made, Published, Refusal, FOLDER};
use specula_core::Json;
use specula_effectus as fx;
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

/// **The hook for the measured check** (`caller_flash_hz`): how often `effect` played with
/// `params` flashes, in flashes a second (WCAG 2.3.1 allows 3), as an agent's own call is checked
/// on its connection thread ([`on_caller`]) before it is handed to the engine. Today the
/// analytic rule (`specula_scintilla::flash`); when this branch is joined with the particle
/// lane's (`m6-scintilla2`), its measured check at the reference view is called here, and only
/// here: one function, the caller's thread only, never the engine's.
pub(crate) fn caller_flash_hz(effect: &Effect, params: &Params) -> f32 {
    specula_scintilla::flash::flash(effect, params).hz
}

/// What a write's component plays, as the caller's thread sees it.
struct Spec<'a> {
    op: Option<usize>,
    effect: &'a str,
    args: Option<&'a Json>,
    params: &'a Params,
}

/// **On the calling agent's own connection thread**, before the engine sees the call: composes
/// and checks for flashing what a spawn, a set, each op of a batch (in order), a preview's or a
/// check's subject plays, into the shared store, so the engine thread finds it composed; up to
/// [`CALLER_COMPOSE_BUDGET`] compositions and [`CALLER_FLASH_BUDGET`] flash checks a call, past
/// which the rest wait to be composed and checked on a worker (and are not drawn until they
/// are). Refuses (`Err`, the answer as the write policy words it) a component whose composition
/// fails or whose params flash more than 3 times a second. `Ok(Some(note))`: what the answer
/// adds (`effect_note`): an overdraw past vfx_check's error at its reference view, the gore
/// setting's words, and for a batch, or a call past the budget, how many were checked and how
/// many wait.
pub(crate) fn on_caller(command: &crate::tools::Command, published: &Published) -> Result<Option<Json>, crate::world::WorldError> {
    use crate::tools::Command;
    use crate::vfx_tools::{Subject, VfxCall};
    use crate::world::Op;
    let Some((fx, world)) = published.get() else { return Ok(None) };
    let mut specs: Vec<Spec> = Vec::new();
    let mut batch = false;
    match command {
        Command::Vfx(VfxCall::Preview { subject: Subject::Name(n, a), .. } | VfxCall::Check { subject: Subject::Name(n, a), .. }) => {
            // A subject is composed here so the engine finds it; its faults are the engine's to say.
            if matches!(check(n, a.as_ref(), &fx, |x| world.contains_key(x)), Ok(Is::Composable)) {
                let _ = compose_stored(n, split(a.as_ref()).composed.as_ref(), &fx);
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
    let (mut checked, mut waiting) = (0usize, 0usize);
    // (key, params) checked in this call.
    let mut seen: Vec<(u64, [u32; 9])> = Vec::new();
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
        let (effect, composite, k) = match is {
            Is::World => match world.get(s.effect) {
                Some(e) => (Arc::clone(e), None, key(s.effect, None) ^ 1),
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
                    Ok((e, c)) => (e, Some(c), key(s.effect, composed.as_ref())),
                    Err(r) => return Err(at(r.to_world_error())),
                }
            }
        };
        if pk != none && !seen.contains(&(k, pk)) {
            if flash_here >= CALLER_FLASH_BUDGET {
                waiting += 1;
                continue;
            }
            flash_here += 1;
            seen.push((k, pk));
            let hz = caller_flash_hz(&effect, &Params { seed: 0, ..*s.params });
            if hz > specula_scintilla::effect::MAX_FLASH_HZ {
                return Err(at(photosensitive(s.effect, hz)));
            }
        }
        checked += 1;
        // The first component's notes (a batch's would repeat for every op).
        if checked == 1 {
            let params = Params { seed: 0, ..*s.params };
            if let Some(over) = fxcheck::check(&effect, &params, &Limits::default(), None).into_iter().find(|c| c.check == "overdraw" && !c.ok) {
                note.set("check", Json::from("overdraw"));
                note.set("fill_screens", Json::from((f64::from(over.value) * 100.0).round() / 100.0));
                note.set("limit", Json::from((f64::from(over.limit) * 100.0).round() / 100.0));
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
    if batch || waiting > 0 {
        note.set("effects_checked", Json::from(checked));
        note.set("effects_waiting", Json::from(waiting));
        if waiting > 0 {
            note.set(
                "effects_note",
                Json::from(format!(
                    "{checked} components were composed and checked for flashing before the write; {waiting} past this call's budget ({CALLER_COMPOSE_BUDGET} compositions, {CALLER_FLASH_BUDGET} flash checks) are written unchecked for flashing and composed on the engine's workers, each drawn once its composition is back (vfx_info reports what the analytic rule says of each composition)"
                )),
            );
        }
    }
    Ok(note.as_object().is_some_and(|o| !o.is_empty()).then_some(note))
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
        let note = on_caller(&crate::tools::Command::Batch(ops), &published).unwrap().expect("a batch says what it checked");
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
        let e = on_caller(&crate::tools::Command::Spawn(loud()), &published).unwrap_err();
        assert_eq!(e.code, "photosensitive");
        let j = e.to_json();
        assert!(j.get("flash_hz").and_then(Json::as_f64).is_some_and(|h| h > 3.0) && j.get("limit_hz").and_then(Json::as_f64) == Some(3.0), "{j}");
        let calm = crate::world::SpawnSpec::new(crate::world::Shape::Group);
        let e = on_caller(&crate::tools::Command::Batch(vec![crate::world::Op::Spawn(calm), crate::world::Op::Spawn(loud())]), &published).unwrap_err();
        assert_eq!(e.to_json().get("op").and_then(Json::as_u64), Some(1));
    }
}
