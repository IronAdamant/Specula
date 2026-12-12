//! Elementa's tools (docs/design/EFFECTUS.md, "Elementa in the engine"):
//!
//! - `elementa_info`: what is tracked and burning now, the limits and whether they are biting,
//!   `crowded_cells`, the last step's counted cost, the worst case the limits allow, and one
//!   thing's state or a page of things by phase. Answered on the engine thread from what it
//!   holds (a pass over the nodes and the grid's entries at most: bounded by the node limit).
//! - `elementa_check`: a prediction of a scenario (acts at its start, a wind, an ambient heat,
//!   a number of ticks) from the state now, run on a copy on a worker (`Engine::offload`),
//!   bounded by the crate's `MAX_CHECK_OPS` whatever is asked, its bound said in the answer.
//!   Nothing in the world moves in a prediction. Its caller may cancel it (`cancel: true`); a
//!   lead may cancel another agent's with `force` (logged on the board by the caller, as a job's
//!   forced cancel is). A session that closes cancels its own.

use crate::elementa::{Asked, MAX_PENDING_ACTS};
use crate::jobs::{JobOwner, Reply};
use crate::journal::Writer;
use crate::schedule::Class;
use crate::tools::{bool_arg, check_keys, int_arg, num_in, string_arg, vec3_arg, Command, Request};
use crate::world::WorldError;
use specula_core::math::Vec3;
use specula_core::Json;
use specula_elementa::{ActKind, Scenario, Target, MAX_CHECK_OPS, MAX_CHECK_TICKS};
use specula_protocol::{SessionInfo, ToolDef, ToolOutput};

/// Things one `elementa_info` page lists, at most.
pub const MAX_LIST: usize = 256;
/// Predictions waiting at once (each also counts against its agent's worker slots).
pub const MAX_CHECKS: usize = 16;
/// The ceiling of an answer, bytes.
pub const MAX_ANSWER_BYTES: usize = 64 * 1024;
/// The default length of a prediction, ticks (10 s at 60 Hz).
pub const DEFAULT_TICKS: u64 = 600;

/// A scenario as asked, in world coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckSpec {
    pub acts: Vec<Asked>,
    pub ticks: u32,
    pub wind: Option<Vec3>,
    pub ambient: Option<f32>,
    pub max_ops: u64,
}

#[derive(Debug)]
pub enum ElementaCall {
    Info { id: Option<u64>, list: Option<(String, u64, usize)> },
    Check(CheckSpec),
    /// Cancels the caller's own predictions and the claims check of its elements.json write
    /// (`agent` and `force`: a lead's of another agent).
    Cancel { agent: Option<String>, force: bool },
}

impl ElementaCall {
    pub fn class(&self) -> Class {
        match self {
            ElementaCall::Check(_) => Class::Big,
            _ => Class::Read,
        }
    }
}

/// The predictions in flight: each one's owner and where its answer goes. Kept across a world's
/// replacement (a prediction answers about the state it was asked from).
#[derive(Default)]
pub struct Checks {
    next: u64,
    /// Each one's id, owner, answer, and the flag that stops its worker at its next tick.
    open: Vec<(u64, JobOwner, Reply, Stop)>,
}

/// Set to stop a prediction's worker (it looks before each tick).
type Stop = std::sync::Arc<std::sync::atomic::AtomicBool>;

impl Checks {
    fn add(&mut self, owner: JobOwner, reply: Reply, stop: Stop) -> Option<u64> {
        if self.open.len() >= MAX_CHECKS {
            return None;
        }
        self.next += 1;
        self.open.push((self.next, owner, reply, stop));
        Some(self.next)
    }

    /// Takes one out; its worker is told to stop (a no-op once it has finished).
    fn take(&mut self, id: u64) -> Option<(JobOwner, Reply, Stop)> {
        let i = self.open.iter().position(|(j, _, _, _)| *j == id)?;
        let (_, o, r, s) = self.open.remove(i);
        s.store(true, std::sync::atomic::Ordering::Relaxed);
        Some((o, r, s))
    }

    /// Predictions waiting.
    pub fn len(&self) -> usize {
        self.open.len()
    }

    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }
}

fn act_kind(word: &str) -> Result<ActKind, String> {
    match word {
        "ignite" => Ok(ActKind::Ignite),
        "chill" => Ok(ActKind::Chill),
        "wet" => Ok(ActKind::Wet),
        _ => Err(format!("'act' must be ignite, chill or wet, not '{}'", crate::bounds::echo(word))),
    }
}

/// One act of a scenario: `{act, at, radius, amount}` or `{act, id, amount}`.
fn act_arg(v: &Json, i: usize) -> Result<Asked, String> {
    check_keys(v, &format!("acts[{i}]"), &[&["act", "at", "radius", "id", "amount"]])?;
    let kind = act_kind(string_arg(v, "act")?.ok_or_else(|| format!("acts[{i}] needs 'act': ignite, chill or wet"))?)?;
    let amount = num_in(v, "amount", 0.0..=2.0)?.unwrap_or(1.0);
    let target = match (int_arg(v, "id", 0, u64::MAX)?, vec3_arg(v, "at")?) {
        (Some(id), None) => Target::Node(id),
        (None, Some(at)) => Target::Sphere { at, radius: num_in(v, "radius", 0.0..=specula_elementa::sim::MAX_ACT_RADIUS)?.unwrap_or(1.0) },
        _ => return Err(format!("acts[{i}] takes an entity 'id', or 'at' (and 'radius', default 1 m)")),
    };
    Asked::check(kind, target, amount).map_err(|m| format!("acts[{i}]: {m}"))
}

/// The tools' arguments (`None`: not an Elementa tool).
pub fn parse(name: &str, args: &Json) -> Option<Result<ElementaCall, String>> {
    let call = match name {
        "elementa_info" => (|| {
            check_keys(args, name, &[&["id", "list", "after", "limit"]])?;
            let list = match string_arg(args, "list")? {
                None => None,
                Some(w @ ("tracked" | "burning" | "burnt" | "frozen" | "intact")) => {
                    Some((w.to_owned(), int_arg(args, "after", 0, u64::MAX)?.unwrap_or(0), int_arg(args, "limit", 1, MAX_LIST as u64)?.unwrap_or(32) as usize))
                }
                Some(w) => return Err(format!("'list' must be tracked, burning, burnt, frozen or intact, not '{}'", crate::bounds::echo(w))),
            };
            Ok(ElementaCall::Info { id: int_arg(args, "id", 0, u64::MAX)?, list })
        })(),
        "elementa_check" => (|| {
            check_keys(args, name, &[&["acts", "ignite", "radius", "heat", "ticks", "wind", "ambient", "max_ops", "cancel", "agent", "force"]])?;
            if bool_arg(args, "cancel")? == Some(true) {
                let agent = string_arg(args, "agent")?.map(|s| s.chars().take(64).collect());
                return Ok(ElementaCall::Cancel { agent, force: bool_arg(args, "force")?.unwrap_or(false) });
            }
            let mut acts = Vec::new();
            if let Some(list) = args.get("acts").filter(|a| !a.is_null()) {
                let list = list.as_array().ok_or("'acts' must be an array of {act, at, radius, amount} or {act, id, amount}")?;
                if list.len() > MAX_PENDING_ACTS {
                    return Err(format!("'acts' lists {} acts; a scenario starts with at most {MAX_PENDING_ACTS}", list.len()));
                }
                for (i, a) in list.iter().enumerate() {
                    acts.push(act_arg(a, i)?);
                }
            }
            if let Some(points) = args.get("ignite").filter(|a| !a.is_null()) {
                let points = points.as_array().ok_or("'ignite' must be an array of points [x, y, z]")?;
                let radius = num_in(args, "radius", 0.0..=specula_elementa::sim::MAX_ACT_RADIUS)?.unwrap_or(1.0);
                let heat = num_in(args, "heat", 0.0..=1.0)?.unwrap_or(1.0);
                if acts.len() + points.len() > MAX_PENDING_ACTS {
                    return Err(format!("a scenario starts with at most {MAX_PENDING_ACTS} acts ('acts' and 'ignite' together)"));
                }
                for (i, p) in points.iter().enumerate() {
                    let at = vec3_arg(&Json::obj([("at", p.clone())]), "at")?.ok_or_else(|| format!("ignite[{i}] must be [x, y, z]"))?;
                    acts.push(Asked::check(ActKind::Ignite, Target::Sphere { at, radius }, heat).map_err(|m| format!("ignite[{i}]: {m}"))?);
                }
            }
            let wind = vec3_arg(args, "wind")?;
            if wind.is_some_and(|w| w.length() > specula_elementa::sim::MAX_WIND) {
                return Err(format!("'wind' is in m/s, at most {} long", specula_elementa::sim::MAX_WIND));
            }
            Ok(ElementaCall::Check(CheckSpec {
                acts,
                ticks: int_arg(args, "ticks", 1, u64::from(MAX_CHECK_TICKS))?.unwrap_or(DEFAULT_TICKS) as u32,
                wind,
                ambient: num_in(args, "ambient", -1.0..=1.0)?,
                max_ops: int_arg(args, "max_ops", 1, MAX_CHECK_OPS)?.unwrap_or(MAX_CHECK_OPS),
            }))
        })(),
        _ => return None,
    };
    Some(call)
}

pub fn definitions() -> Vec<ToolDef> {
    let int = |lo: u64, hi: u64, d: &str| Json::obj([("type", Json::from("integer")), ("minimum", Json::from(lo)), ("maximum", Json::from(hi)), ("description", Json::from(d))]);
    let num = |lo: f64, hi: f64, d: &str| Json::obj([("type", Json::from("number")), ("minimum", Json::from(lo)), ("maximum", Json::from(hi)), ("description", Json::from(d))]);
    let s = |max: usize, d: &str| Json::obj([("type", Json::from("string")), ("maxLength", Json::from(max)), ("description", Json::from(d))]);
    let b = |d: &str| Json::obj([("type", Json::from("boolean")), ("description", Json::from(d))]);
    let point = || Json::obj([("type", Json::from("array")), ("minItems", Json::from(3)), ("maxItems", Json::from(3)), ("items", Json::obj([("type", Json::from("number")), ("minimum", Json::from(-1.0e6)), ("maximum", Json::from(1.0e6))]))]);
    let schema = |props: Vec<(&str, Json)>| Json::obj([("type", Json::from("object")), ("properties", Json::obj(props)), ("required", Json::arr([]))]);
    let r = f64::from(specula_elementa::sim::MAX_ACT_RADIUS);
    let act = Json::obj([
        ("type", Json::from("object")),
        ("maxProperties", Json::from(5)),
        (
            "properties",
            Json::obj([
                ("act", s(8, "ignite, chill or wet")),
                ("at", point()),
                ("radius", num(0.0, r, "Metres (default 1)")),
                ("id", int(0, u64::MAX, "An entity, instead of at and radius")),
                ("amount", num(0.0, 2.0, "Heat (ignite, 0..1), heat taken (chill, 0..2), wetness (wet, 0..1); default 1")),
            ]),
        ),
    ]);
    vec![
        ToolDef {
            name: "elementa_info".into(),
            description: format!(
                "Fire, cold and wetness now (docs/design/EFFECTUS.md): whether anything runs and from which config (elements.json \
                 at the project's root, else the built-in materials), the limits (nodes, burning, work a step, cell, reach) and \
                 whether each is biting, things waiting for room under the node limit, crowded_cells (where no ember can land), \
                 the last step's counted cost (ops, work, cells looked up, grid update, deferred and truncated nodes), the worst \
                 case the limits allow (counted, the same on every machine), this machine's step time (a reading), acts and \
                 events told, and things whose `element` prop is wrong. id: one thing's state. list (tracked, burning, burnt, \
                 frozen, intact): a page of things, at most {MAX_LIST}, from after. A thing is tracked by the prop element \
                 (\"wood\" or {{material, fuel_s, heat, wet, size}}) or a tag elements.json maps. Read-only."
            ),
            input_schema: schema(vec![
                ("id", int(0, u64::MAX, "One thing's state (its entity id)")),
                ("list", s(8, "tracked, burning, burnt, frozen or intact: a page of things")),
                ("after", int(0, u64::MAX, "The page starts at this entity id (next_after of the page before)")),
                ("limit", int(1, MAX_LIST as u64, "Things a page (default 32)")),
            ]),
        },
        ToolDef {
            name: "elementa_check".into(),
            description: format!(
                "Predicts what fire, cold and wetness will do from the state now, without running the game: acts at the start \
                 (ignite points with radius and heat, or acts [{{act: ignite|chill|wet, at, radius, amount}} or {{act, id, \
                 amount}}], at most {MAX_PENDING_ACTS}), held for ticks (1..{MAX_CHECK_TICKS}, default {DEFAULT_TICKS}) with \
                 wind (m/s) and ambient heat (-1..1) if given. Answers how many caught, burnt out, were put out, froze and \
                 thawed, up to 64 burnt ids, the peak burning, the first and last ignition and when it went out, the ops spent \
                 against the bound said before it ran (bound_ops), the worst step, steps the work limit cut, crowded_cells, and \
                 the end state's hash. Nothing moves in a prediction: a run where nothing moves and the same acts come at the \
                 next tick ends at the same hash. Run on a worker, at most {MAX_CHECK_OPS} ops (max_ops lowers it); cancel: \
                 true ends your own (force and agent: a lead's of another agent). Read-only."
            ),
            input_schema: schema(vec![
                ("ignite", Json::obj([("type", Json::from("array")), ("maxItems", Json::from(MAX_PENDING_ACTS)), ("items", point()), ("description", Json::from("Points to ignite at the start"))])),
                ("radius", num(0.0, r, "The ignite points' radius, metres (default 1)")),
                ("heat", num(0.0, 1.0, "The ignite points' heat (default 1)")),
                ("acts", Json::obj([("type", Json::from("array")), ("maxItems", Json::from(MAX_PENDING_ACTS)), ("items", act), ("description", Json::from("Acts at the start, in order"))])),
                ("ticks", int(1, u64::from(MAX_CHECK_TICKS), "How long, in ticks")),
                ("wind", point()),
                ("ambient", num(-1.0, 1.0, "Ambient heat held (below 0 a winter)")),
                ("max_ops", int(1, MAX_CHECK_OPS, "A lower ceiling on the ops spent")),
                ("cancel", b("End your own predictions still running, and the claims check of your elements.json write")),
                ("agent", s(64, "With cancel and force: another agent's (a lead)")),
                ("force", b("With cancel and agent: a lead's cancel of another agent's")),
            ]),
        },
    ]
}

fn world_error(e: &WorldError) -> ToolOutput {
    ToolOutput::error(e.to_json().to_string())
}

/// An answer held to its ceiling.
fn bounded(j: Json) -> ToolOutput {
    let text = j.to_string();
    if text.len() > MAX_ANSWER_BYTES {
        return world_error(&WorldError::new("too_large", format!("the answer would be {} bytes; at most {MAX_ANSWER_BYTES}: ask a smaller page", text.len())));
    }
    ToolOutput::text(text)
}

impl CheckSpec {
    /// The scenario as Elementa takes it (the acts' places offset).
    pub(crate) fn scenario(&self) -> Scenario {
        let o = crate::elementa::offset();
        let acts = self
            .acts
            .iter()
            .map(|a| specula_elementa::Act {
                kind: a.kind,
                target: match a.target {
                    Target::Node(id) => Target::Node(id),
                    Target::Sphere { at, radius } => Target::Sphere { at: at + o, radius },
                },
                amount: a.amount,
            })
            .collect();
        Scenario { acts, wind: self.wind, ambient: self.ambient, ticks: self.ticks, max_ops: self.max_ops }
    }
}


/// A prediction's answer from its worker: what it found, its end hash and why it may not be
/// exact, or the crate's refusal.
type Predicted = Result<(specula_elementa::Prediction, u64, Option<&'static str>, Vec<(u64, u32, Option<u32>)>), specula_elementa::ElementaError>;

impl crate::Engine {
    /// `elementa_info` and a cancel of predictions (answered at once).
    pub(crate) fn elementa_call(&mut self, call: ElementaCall, w: Writer, session: &SessionInfo) -> ToolOutput {
        match call {
            ElementaCall::Info { id: Some(id), .. } => match self.elementa.sim() {
                Some(sim) => match crate::elementa::node_json(sim, id, &self.world) {
                    Json::Null => world_error(&WorldError::new("not_tracked", format!("entity {id} is not tracked by Elementa (it carries no prop 'element' and no tag elements.json maps)")).with("id", id)),
                    j => bounded(j),
                },
                None => world_error(&WorldError::new("no_elementa", "nothing is tracked: give a thing the prop element (\"wood\") or a tag elements.json maps")),
            },
            ElementaCall::Info { id: None, list } => {
                let list = list.as_ref().map(|(w, after, limit)| (if w == "tracked" { "" } else { w.as_str() }, *after, *limit));
                let mut j = self.elementa.info_json(&self.world, list);
                j.set("checks_running", Json::from(self.elementa.checks.len()));
                bounded(j)
            }
            ElementaCall::Cancel { agent, force } => {
                let me = JobOwner::of(w);
                let authority = crate::authority::authority(&self.swarm, &session.id);
                let other = agent.filter(|a| *a != me.name);
                if other.is_some() && !(force && authority >= crate::authority::Authority::Lead) {
                    return world_error(&crate::authority::refusal(crate::authority::Site::JobNotYours, "another agent's prediction is theirs: only they may cancel it (a lead may, with force)").with("needs", crate::authority::Authority::Lead.name()));
                }
                let theirs = |o: &JobOwner| match &other {
                    Some(name) => o.name == *name,
                    None => o.is(&me),
                };
                let ids: Vec<u64> = self.elementa.checks.open.iter().filter(|(_, o, _, _)| theirs(o)).map(|(id, _, _, _)| *id).collect();
                for id in &ids {
                    if let Some((_, reply, _)) = self.elementa.checks.take(*id) {
                        let _ = reply.refuse(&WorldError::new("cancelled", format!("this prediction was cancelled by {}", me.name)).with("by", me.name.as_str()));
                    }
                }
                // The claims check of an elements.json write, when it is theirs (AGENTS rule 14: its
                // owner cancels it, a lead with force; the slot refuses anyone else).
                if self.elements_check.get().is_some_and(|j| j.state.load(std::sync::atomic::Ordering::Acquire)) {
                    self.elements_check.take();
                }
                let mut writes = 0;
                if self.elements_check.get().is_some_and(|j| theirs(&j.owner)) {
                    match self.elements_check.cancel(&me, authority, force) {
                        Ok(Some(job)) => {
                            job.answer(crate::project_tools::Committed::Refused(WorldError::new("cancelled", format!("this elements.json write was cancelled by {} while its claims check read; nothing was written", me.name)).with("by", me.name.as_str())));
                            writes = 1;
                        }
                        Ok(None) => {}
                        Err(e) => return world_error(&e),
                    }
                }
                ToolOutput::text(Json::obj([("cancelled", Json::from(ids.len())), ("cancelled_writes", Json::from(writes)), ("forced", Json::from(other.is_some()))]).to_string())
            }
            ElementaCall::Check(_) => world_error(&WorldError::new("internal", "elementa_check is answered by its worker")),
        }
    }

    /// `elementa_check`: a copy of the state now and the reading of its fates, in the steps of a
    /// step job ([`ForecastJob`]), then the copy run on a worker, answered when done.
    pub(crate) fn start_elementa_check(&mut self, request: Request) {
        let Command::Elementa(ElementaCall::Check(spec)) = request.command else { return };
        let owner = JobOwner { name: self.swarm.agent_name(&request.session), key: self.swarm.key(&request.session) };
        let job = ForecastJob { spec: Some(spec), owner: owner.clone(), session: request.session.id.clone(), call: request.call, at: None, restarts: 0 };
        self.step_job(crate::steps::StepStart { owner, session: request.session.id.clone(), call: request.call, reply: request.reply, deadline: request.deadline, class: Class::Big }, Box::new(job));
    }

    /// The prediction itself, once its ground is read: on a worker, answered by `reply`.
    #[allow(clippy::too_many_arguments, reason = "the prediction's copy, ground and spec, and whose call it answers: one each")]
    fn run_elementa_check(&mut self, copy: Box<specula_elementa::Elementa>, forecast: crate::elementa::Forecast, spec: CheckSpec, owner: JobOwner, session: &str, call: u64, reply: Reply) -> Option<ToolOutput> {
        // The acts already waiting come first, as at the run's next tick (at most 64 in all).
        let mut spec = spec;
        let mut acts = self.elementa.pending().to_vec();
        acts.extend(spec.acts);
        acts.truncate(MAX_PENDING_ACTS);
        spec.acts = acts;
        let scenario = spec.scenario();
        // Said before it runs: the most its ticks and acts can cost, and the ceiling it stops at
        // (the step that reaches the ceiling is its last).
        let bound = copy.check_bound(scenario.ticks, scenario.acts.len());
        let ceiling = scenario.max_ops.min(MAX_CHECK_OPS);
        let (from_tick, nodes) = (self.clock.tick(), copy.nodes().len());
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let Some(id) = self.elementa.checks.add(owner.clone(), reply.clone(), std::sync::Arc::clone(&stop)) else {
            return Some(world_error(&WorldError::new("job_busy", format!("{MAX_CHECKS} predictions are running; call again in a moment")).with("retry_after_s", 1).with("retry", true)));
        };
        let kind = crate::workers::JobKind::ElementaCheck;
        let o = crate::workers::Offload::agent(kind, owner, session, call).class(Class::Big);
        let work = move |cancel: &crate::workers::Cancel| {
            let stopped = || cancel.is_set() || stop.load(std::sync::atomic::Ordering::Relaxed);
            let cell = std::cell::RefCell::new(forecast);
            let p = copy.check_hooked(&scenario, |sim| cell.borrow_mut().before(sim), |sim, _| cell.borrow_mut().after(sim), stopped);
            let f = cell.into_inner();
            let parts: Vec<(u64, u32, Option<u32>)> = f.parts.iter().map(|(id, (a, b))| (*id, *a, *b)).collect();
            p.map(|p| (p, f.hash, f.inexact, parts))
        };
        let then = move |e: &mut crate::Engine, r: Result<Predicted, crate::workers::Failed>| {
            let Some((_, reply, _)) = e.elementa.checks.take(id) else { return };
            let out = match r {
                Ok(Ok((p, hash, inexact, parts))) => {
                    let mut j = p.to_json();
                    j.set("from_tick", Json::from(from_tick));
                    j.set("nodes", Json::from(nodes));
                    // The one state hash (world_hash's elementa.state_hash and recent give the same).
                    j.set("hash", Json::from(format!("{hash:016x}")));
                    j.set("exact", Json::from(inexact.is_none()));
                    if let Some(why) = inexact {
                        j.set("why_not_exact", Json::from(why));
                    }
                    j.set("said_before", Json::obj([("bound_ops", Json::from(bound)), ("ceiling_ops", Json::from(ceiling))]));
                    // Things fire took over several ticks (more below them than a tick takes):
                    // the step it began and how many ticks it took (null: not gone by the end).
                    if !parts.is_empty() {
                        j.set(
                            "taken_over_ticks",
                            Json::arr(parts.iter().map(|(id, first, last)| {
                                Json::obj([("id", Json::from(*id)), ("from_step", Json::from(*first)), ("ticks", last.map_or(Json::Null, |l| Json::from(l - first + 1)))])
                            })),
                        );
                    }
                    j.set("note", Json::from("from the state at from_tick, on a copy: nothing in the world moved; ticks are counted from the start; hash is Elementa's state hash after the last tick, as world_hash's elementa.recent gives it"));
                    bounded(j)
                }
                Ok(Err(err)) => ToolOutput::error(err.to_json().to_string()),
                Err(f) => f.to_output(kind),
            };
            let _ = reply.send(out);
        };
        if let Err(err) = self.offload(o, work, then) {
            self.elementa.checks.take(id);
            return Some(world_error(&err));
        }
        None
    }
}

/// A reading under way: what it reads against, the copy, its fire, the reader.
type Reading = ((u64, u64, u64, Option<u64>), Box<specula_elementa::Elementa>, crate::elementa::Fire, crate::elementa::FateReader);

/// Predictions' reading of the world restarted at most this many times when the world changed
/// between its steps; past it, refused (`world_changing`, with when to ask again).
const MAX_RESTARTS: u32 = 3;

/// `elementa_check`'s start in the steps of a step job (rule 15): a copy of the state, then the
/// fates read [`crate::elementa::FATE_READS_PER_STEP`] entities a step. The reading holds only
/// while the world stays as it was when the copy was made ([`crate::elementa::Host::forecast_key`]):
/// when it changes between two steps the reading starts again from a new copy, so that the
/// answer is always the prediction from one state (the tick it says), whatever ran between the
/// steps and however many steps it took.
struct ForecastJob {
    spec: Option<CheckSpec>,
    owner: JobOwner,
    session: String,
    call: u64,
    at: Option<Reading>,
    restarts: u32,
}

impl crate::steps::StepJob for ForecastJob {
    fn kind(&self) -> &'static str {
        "elementa_check"
    }

    fn step(&mut self, e: &mut crate::Engine, reply: &Reply) -> crate::steps::Step {
        use crate::steps::Step;
        let key = e.elementa.forecast_key(&e.world, e.world_generation);
        if self.at.as_ref().is_some_and(|(k, ..)| *k != key) {
            self.at = None;
            self.restarts += 1;
            if self.restarts > MAX_RESTARTS {
                return Step::Done(world_error(
                    &WorldError::new("world_changing", format!("the world changed while the prediction read it, {MAX_RESTARTS} times: a prediction is from one state; call again when it is quieter (or with the clock paused)")).with("retry_after_s", 1).with("retry", true),
                ));
            }
        }
        if self.at.is_none() {
            // While every entity is being read a slice a tick, the next ticks read the world as
            // it will be then, which a copy cannot: said, with when to ask again.
            if let Some(after) = e.elementa.walking(&e.world, e.world_generation) {
                return Step::Done(world_error(
                    &WorldError::new("elementa_walking", format!("Elementa is reading every entity, {} a tick by id (the first feed, a restart or a replacement): a prediction from here would not be the run's; call again in a moment", crate::elementa::WALK_PER_TICK))
                        .with("after_id", after.map_or(Json::Null, Json::from))
                        .with("retry_after_s", 1)
                        .with("retry", true),
                ));
            }
            let Some((copy, fire, reader)) = e.elementa.forecast_start(&e.world, e.world_generation) else {
                return Step::Done(world_error(&WorldError::new("no_elementa", "nothing is tracked: give a thing the prop element (\"wood\") or a tag elements.json maps; there is nothing to predict")));
            };
            self.at = Some((key, copy, fire, reader));
        }
        let Some((_, _, _, reader)) = self.at.as_mut() else { return Step::Done(world_error(&WorldError::new("internal", "no prediction under way"))) };
        if !reader.read(&e.world, crate::elementa::FATE_READS_PER_STEP) {
            return Step::More;
        }
        let Some((_, copy, fire, reader)) = self.at.take() else { return Step::Done(world_error(&WorldError::new("internal", "no prediction under way"))) };
        let (copy, forecast) = crate::elementa::Host::forecast_finish(copy, fire, reader);
        let spec = self.spec.take().expect("one prediction a job");
        match e.run_elementa_check(copy, forecast, spec, self.owner.clone(), &self.session, self.call, reply.clone()) {
            Some(out) => Step::Done(out),
            None => Step::Handed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_bounded_and_said_wrong_by_name() {
        let p = |name: &str, a: &str| parse(name, &Json::parse(a).unwrap()).unwrap();
        assert!(matches!(p("elementa_info", "{}"), Ok(ElementaCall::Info { id: None, list: None })));
        assert!(p("elementa_info", r#"{"list": "everything"}"#).is_err());
        assert!(p("elementa_info", r#"{"list": "burning", "limit": 257}"#).is_err());
        assert!(p("elementa_info", r#"{"bogus": 1}"#).unwrap_err().contains("bogus"));
        let Ok(ElementaCall::Check(c)) = p("elementa_check", r#"{"ignite": [[1, 0, 2]], "ticks": 60}"#) else { panic!() };
        assert_eq!((c.acts.len(), c.ticks, c.max_ops), (1, 60, MAX_CHECK_OPS));
        assert!(p("elementa_check", r#"{"ticks": 36001}"#).is_err());
        assert!(p("elementa_check", r#"{"ticks": 0}"#).is_err());
        assert!(p("elementa_check", r#"{"ignite": [[1, 0]]}"#).is_err());
        assert!(p("elementa_check", r#"{"radius": 65, "ignite": [[0, 0, 0]]}"#).is_err());
        assert!(p("elementa_check", r#"{"wind": [100, 0, 0]}"#).is_err());
        assert!(p("elementa_check", r#"{"max_ops": 1073741825}"#).is_err());
        let many = format!(r#"{{"ignite": [{}]}}"#, vec!["[0, 0, 0]"; MAX_PENDING_ACTS + 1].join(", "));
        assert!(p("elementa_check", &many).is_err());
        assert!(p("elementa_check", r#"{"acts": [{"act": "boil", "at": [0, 0, 0]}]}"#).is_err());
        assert!(p("elementa_check", r#"{"acts": [{"act": "chill", "id": 4, "amount": 2}]}"#).is_ok());
        assert!(p("elementa_check", r#"{"acts": [{"act": "wet", "id": 4, "amount": 2}]}"#).is_err(), "wetness is at most 1");
        assert!(matches!(p("elementa_check", r#"{"cancel": true}"#), Ok(ElementaCall::Cancel { agent: None, force: false })));
        // Every argument has a limit in its schema.
        for d in definitions() {
            let props = d.input_schema.get("properties").and_then(Json::as_object).unwrap();
            for (k, v) in props {
                let t = v.get("type").and_then(Json::as_str).unwrap();
                let limited = match t {
                    "integer" | "number" => v.get("maximum").is_some(),
                    "string" => v.get("maxLength").is_some(),
                    "array" => v.get("maxItems").is_some(),
                    "boolean" => true,
                    _ => false,
                };
                assert!(limited, "{}.{k} has no limit", d.name);
            }
        }
    }
}
