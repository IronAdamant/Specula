//! `anim_check` and `anim_filmstrip` as step jobs (docs/design/WORKERS.md, C2 and C3): a check
//! (one clip, state or transition) or a filmstrip tile (one render and readback) per step, between
//! frames within the step jobs' share of the engine thread, and the sheet's encode and writes on a
//! worker. In one call, 256 clips took 1.2 s and a 12-row filmstrip 322 ms (class C, 2026-10-29).
//!
//! A child of `anim_tools` (it shares its helpers). The world may change between steps: an entity
//! filmstrip whose entity is deleted stops (`changed_during_job`); a recipe filmstrip holds its
//! build pinned on the GPU until it ends.

use super::*;
use crate::capture::Answer;
use crate::steps::{Step, StepJob, StepStart};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};

/// Keys of filmstrips' GPU pins (apart from the studio's call ids).
static PIN_KEYS: AtomicU64 = AtomicU64::new(1 << 62);

/// Maximum entities collected in one connected interaction snapshot for `anim_check { interactions: true }`.
const MAX_INTERACT_SNAPSHOT: usize = 64;
/// Frames evaluated per cancellable slice inside `InteractionCheckJob::run_until`.
const INTERACT_SLICE_FRAMES: usize = 32;

/// Cloned per-entity state for off-engine-thread interaction verification (`AGENTS.md` Rule 15).
struct InteractSnapshotActor {
    actor: checks::InteractionCheckActor,
    anim: Option<crate::world::AnimSpec>,
    anim_set: Option<Arc<AnimSet>>,
    scale: f32,
    /// Uncached model spec + world anim-asset overlay captured on the engine thread (zero I/O)
    /// so `InteractionCheckJob::run_until` can build its `Model` + `Skeleton` + `landmarks`
    /// off-thread when the entity has not been rendered/built in `ModelLibrary` yet.
    pending_model: Option<(crate::world::ModelSpec, Option<crate::anim::AssetSet>)>,
}

/// Off-engine-thread job for `anim_check { entity, interactions: true, sample_hz, duration_s }`.
pub(super) struct InteractionCheckJob {
    subject_id: u64,
    subject_path: String,
    actors: Vec<InteractSnapshotActor>,
    library: Option<Arc<crate::models::SharedLibrary>>,
    sample_hz: f32,
    duration_s: f32,
    t0: f64,
    max_checks: usize,
}

impl InteractionCheckJob {
    /// Captures a bounded deterministic snapshot of the entity and its connected interaction graph
    /// on the engine thread so the solver runs strictly on a worker thread.
    ///
    /// Enforces `world_scopes` on both the subject and every BFS neighbor, and builds reverse
    /// interaction edges in a single O(N) pass over `e.world.entities()`.
    pub(super) fn new(
        e: &mut Engine,
        key: &EntityKey,
        world_scopes: &[String],
        sample_hz: f32,
        duration_s: f32,
        max_checks: usize,
    ) -> Result<Self, ToolOutput> {
        let subject_id = e.world.resolve(key).map_err(|err| world_error(&err))?;
        let subject_path = e.world.path_of(subject_id);
        if !world_scopes.is_empty() {
            crate::authority::require_world_scope(world_scopes, &subject_path, "anim_check")
                .map_err(|err| world_error(&err))?;
        }
        let t0 = e.time_s();

        // Build reverse interaction edges in a single O(N) pass so BFS never rescans the world.
        let mut reverse_edges: std::collections::BTreeMap<u64, Vec<u64>> = std::collections::BTreeMap::new();
        for other in e.world.entities() {
            if let Some(sock) = &other.parent_socket {
                reverse_edges.entry(sock.target_entity).or_default().push(other.id);
            }
            for c in &other.interactions {
                reverse_edges.entry(c.target_entity_id()).or_default().push(other.id);
            }
        }

        // Collect connected interaction component deterministically (BFS in ascending id order),
        // strictly filtering every neighbor against `world_scopes`.
        let in_scope = |world: &crate::world::World, id: u64| -> bool {
            if world_scopes.is_empty() {
                return true;
            }
            crate::authority::path_in_world_scopes(world_scopes, &world.path_of(id))
        };
        let mut visited = std::collections::BTreeSet::new();
        let mut queue = VecDeque::new();
        visited.insert(subject_id);
        queue.push_back(subject_id);
        while let Some(cur_id) = queue.pop_front() {
            if visited.len() >= MAX_INTERACT_SNAPSHOT {
                break;
            }
            let Some(ent) = e.world.get(cur_id) else {
                continue;
            };
            let mut neighbors = std::collections::BTreeSet::new();
            if let Some(sock) = &ent.parent_socket {
                neighbors.insert(sock.target_entity);
            }
            for c in &ent.interactions {
                neighbors.insert(c.target_entity_id());
            }
            if let Some(incoming) = reverse_edges.get(&cur_id) {
                for &oid in incoming {
                    neighbors.insert(oid);
                }
            }
            for nid in neighbors {
                if visited.len() < MAX_INTERACT_SNAPSHOT
                    && e.world.get(nid).is_some()
                    && in_scope(&e.world, nid)
                    && visited.insert(nid)
                {
                    queue.push_back(nid);
                }
            }
        }

        let lib = e.library.lock();
        let mut actors = Vec::with_capacity(visited.len());
        for &id in &visited {
            let Some(ent) = e.world.get(id) else {
                continue;
            };
            let label = e.world.path_of(id);
            let m = ent.model();
            let c = &m.cols;
            let world_transform = specula_anim::math::Affine {
                cols: [
                    [c[0][0], c[0][1], c[0][2]],
                    [c[1][0], c[1][1], c[1][2]],
                    [c[2][0], c[2][1], c[2][2]],
                ],
                t: [c[3][0], c[3][1], c[3][2]],
            };
            let anim_set = ent.resolved_model().and_then(|rm| lib.anim_set(rm.handle));
            let mut skeleton = anim_set.as_ref().map(|s| s.skeleton.clone());
            let mut landmarks = Vec::new();
            let mut has_built = false;
            if let Some(rm) = ent.resolved_model() {
                if let Some(built) = lib.built(rm.handle) {
                    has_built = true;
                    landmarks = built.model.extras.landmarks.clone();
                    if skeleton.is_none() {
                        skeleton = built
                            .model
                            .rig
                            .as_ref()
                            .and_then(|r| specula_anim::Skeleton::from_rig(r).ok());
                    }
                }
            }
            let pending_model = if !has_built {
                ent.model.as_ref().map(|spec| {
                    let overlay = lib.anim_assets_for(&spec.recipe).cloned();
                    (spec.clone(), overlay)
                })
            } else {
                None
            };
            let facial = e
                .models
                .get_facial(id)
                .map(|p| specula_anim::facial::FacialController::new(p, t0));
            // Strip references pointing to out-of-scope entities when `world_scopes` is active.
            let parent_socket = ent
                .parent_socket
                .clone()
                .filter(|s| world_scopes.is_empty() || visited.contains(&s.target_entity));
            let interactions: Vec<_> = ent
                .interactions
                .iter()
                .filter(|c| world_scopes.is_empty() || visited.contains(&c.target_entity_id()))
                .cloned()
                .collect();
            actors.push(InteractSnapshotActor {
                actor: checks::InteractionCheckActor {
                    entity_id: id,
                    label,
                    world_transform,
                    skeleton,
                    landmarks,
                    parent_socket,
                    interactions,
                    facial,
                },
                anim: ent.anim.clone(),
                anim_set,
                scale: crate::anim::entity_scale(ent),
                pending_model,
            });
        }
        drop(lib);

        Ok(Self {
            subject_id,
            subject_path,
            actors,
            library: Some(Arc::clone(&e.library)),
            sample_hz,
            duration_s,
            t0,
            max_checks,
        })
    }

    fn run_until(self, cancel: &crate::workers::Cancel) -> ToolOutput {
        let flag = cancel.flag();
        self.run_until_with(flag, || cancel.is_set())
    }

    fn run_until_with(mut self, cancel_flag: Arc<std::sync::atomic::AtomicBool>, cancelled: impl Fn() -> bool) -> ToolOutput {
        if cancelled() {
            return error("cancelled", "the session closed; the interaction checks stopped");
        }
        // Build any uncached participant entity off-thread so cold, never-rendered targets
        // provide their real Skeleton, landmarks and AnimSet instead of failing `missing_target`.
        if let Some(lib) = self.library.as_ref() {
            for snap in &mut self.actors {
                if cancelled() {
                    return error("cancelled", "the session closed; the interaction checks stopped");
                }
                if let Some((spec, anim_assets)) = snap.pending_model.take() {
                    if let Some(data) = lib.build_for_interaction_check(&spec, anim_assets.as_ref(), &cancel_flag) {
                        snap.actor.landmarks = data.landmarks;
                        if snap.actor.skeleton.is_none() {
                            snap.actor.skeleton = data.skeleton;
                        }
                        if snap.anim_set.is_none() {
                            snap.anim_set = data.anim_set;
                        }
                    }
                }
            }
        }
        if cancelled() {
            return error("cancelled", "the session closed; the interaction checks stopped");
        }
        let check_actors: Vec<checks::InteractionCheckActor> =
            self.actors.iter().map(|s| s.actor.clone()).collect();
        let mut players: std::collections::BTreeMap<u64, GraphPlayer> = std::collections::BTreeMap::new();
        let by_id: std::collections::BTreeMap<u64, &InteractSnapshotActor> =
            self.actors.iter().map(|s| (s.actor.entity_id, s)).collect();

        let hz = if self.sample_hz.is_finite() { self.sample_hz.clamp(1.0, 240.0) } else { 30.0 };
        let dur = if self.duration_s.is_finite() { self.duration_s.clamp(0.0, 10.0) } else { 1.0 };
        let total_steps = if dur <= 1e-6 {
            0usize
        } else {
            (specula_core::dmath::ceil(dur * hz) as usize).clamp(1, 2_400)
        };
        let total_frames = total_steps + 1;

        let mut merged: Option<checks::InteractionCheckReport> = None;
        let mut start_frame = 0usize;
        while start_frame < total_frames {
            if cancelled() {
                return error("cancelled", "the session closed; the interaction checks stopped");
            }
            let chunk_frames = (total_frames - start_frame).min(INTERACT_SLICE_FRAMES);
            let slice_steps = chunk_frames.saturating_sub(1);
            let slice_offset_s = (start_frame as f64) / f64::from(hz);
            let slice_t0 = self.t0 + slice_offset_s;
            let slice_dur = if slice_steps == 0 {
                0.0
            } else {
                (slice_steps as f32) / hz
            };
            let slice_report = checks::check_interactions(
                self.subject_id,
                &check_actors,
                hz,
                slice_dur,
                slice_t0,
                |eid, t| {
                    if cancelled() {
                        return None;
                    }
                    let snap = by_id.get(&eid)?;
                    let sk = snap.actor.skeleton.as_ref()?;
                    let Some(anim) = snap.anim.as_ref() else {
                        return Some(sk.rest_pose());
                    };
                    let set = snap.anim_set.as_ref()?;
                    if let Some(gp) = anim.graph.as_deref() {
                        let graph = set.graph(&gp.graph)?;
                        let g = Graphed { set, graph, scale: snap.scale };
                        let timing = Timing { anchor: anim.start.unwrap_or(0.0), speed: anim.speed };
                        let player = players.entry(eid).or_default();
                        return Some(player.evaluate(g, gp, timing, t, &Surroundings::default()).clone());
                    }
                    let id = set.id(&anim.clip)?;
                    let clip = set.clip(id);
                    let u = anim.clip_time(t);
                    let mut pose = sk.rest_pose();
                    blend::sample(sk, clip, set.track_bones(id), clip.local_time(u), blend::Base::Rest, &mut pose);
                    Some(pose)
                },
            );
            if cancelled() {
                return error("cancelled", "the session closed; the interaction checks stopped");
            }
            merge_interaction_slice(&mut merged, slice_report, slice_offset_s as f32);
            start_frame += chunk_frames;
        }
        let mut report = merged.unwrap_or_default();
        report.sample_hz = hz;
        report.duration_s = dur;

        let mut out = report.to_json(self.max_checks);
        out.set("entity", Json::from(self.subject_path.as_str()));
        out.set("mode", Json::from("interactions"));
        out.set(
            "counts",
            Json::obj([
                ("checks", Json::from(report.report.checks.len())),
                ("failed", Json::from(report.report.failures().count())),
            ]),
        );
        ToolOutput::text(out.to_string())
    }
}

fn is_lower_bound_metric(name: &str) -> bool {
    matches!(name, "eyelid_clearance_mm" | "thumb_oppose_dot")
}

fn merge_interaction_slice(
    acc: &mut Option<checks::InteractionCheckReport>,
    mut slice: checks::InteractionCheckReport,
    offset_s: f32,
) {
    for c in &mut slice.report.checks {
        if let Some(at) = &mut c.at_s {
            *at += offset_s;
        }
    }
    let Some(base) = acc.as_mut() else {
        *acc = Some(slice);
        return;
    };
    base.frames_sampled = base.frames_sampled.saturating_add(slice.frames_sampled);
    for note in slice.report.notes {
        if !base.report.notes.contains(&note) {
            base.report.notes.push(note);
        }
    }
    for sc in slice.report.checks {
        if let Some(existing) = base
            .report
            .checks
            .iter_mut()
            .find(|c| c.check == sc.check && c.subject == sc.subject)
        {
            let worse = if is_lower_bound_metric(sc.check) {
                sc.value < existing.value
            } else {
                sc.value > existing.value
            };
            if worse {
                existing.value = sc.value;
                existing.at_s = sc.at_s;
                existing.detail = sc.detail;
            }
            existing.passed &= sc.passed;
        } else {
            base.report.checks.push(sc);
        }
    }
    for ss in slice.summaries {
        if let Some(existing) = base.summaries.iter_mut().find(|s| {
            s.kind == ss.kind
                && s.target_entity == ss.target_entity
                && s.target_landmark == ss.target_landmark
        }) {
            existing.out_of_cone |= ss.out_of_cone;
            for (k, v) in ss.metrics {
                if let Some((_, ev)) = existing.metrics.iter_mut().find(|(ek, _)| *ek == k) {
                    if is_lower_bound_metric(k) {
                        if v < *ev {
                            *ev = v;
                        }
                    } else if v > *ev {
                        *ev = v;
                    }
                } else {
                    existing.metrics.push((k, v));
                }
            }
        } else {
            base.summaries.push(ss);
        }
    }
}

/// What `anim_check` checks, in order: clips, then states, then transitions.
enum Subject {
    Clip(String),
    State(String, Vec<(String, Value)>),
    Transition(Vec<(String, Value)>, Vec<(String, Value)>, f32),
}

pub(super) struct CheckJob {
    source: String,
    /// The entity checked (its path), when it was an entity.
    entity: Option<String>,
    src: Source,
    rules: MotionRules,
    rig: String,
    graph: String,
    scale: f32,
    todo: VecDeque<Subject>,
    /// Subjects: (clips, states, transitions).
    counts: (usize, usize, usize),
    report: Report,
    max_checks: usize,
}

impl CheckJob {
    /// What to check (refusals as the answer, before any check runs).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(e: &mut Engine, source: Option<String>, seed: Option<u64>, key: Option<EntityKey>, graph_name: &str, clips: Option<Vec<String>>, states: Option<Vec<StateSubject>>, transitions: Vec<TransitionSubject>, scale: Option<f32>, max_checks: usize) -> Result<CheckJob, ToolOutput> {
        // An entity: what it plays now, at its own scale (and its own model seed).
        let (source, effective_seed, entity) = match (source, key) {
            (Some(s), _) => (s, seed, None),
            (None, Some(k)) => {
                let id = e.world.resolve(&k).map_err(|err| world_error(&err))?;
                let ent = e.world.get(id).expect("resolved").clone();
                let Some(m) = ent.model.as_ref() else { return Err(error("not_a_model", format!("{} is not a model entity", e.world.path_of(id)))) };
                (m.recipe.clone(), m.seed, Some(ent))
            }
            (None, None) => return Err(error("invalid_argument", "anim_check takes 'recipe' or the entity")),
        };
        let src = e.anim_source(&source, effective_seed)?;
        let rules = e.motion_rules(&source)?;
        let rig = stem_of(&source);
        let set = Arc::clone(&src.set);
        let mut graph_used = graph_name.to_string();
        let mut state_list: Vec<(String, Vec<(String, Value)>)> = Vec::new();
        let mut clip_list: Vec<String> = Vec::new();
        let mut scale = scale.unwrap_or(1.0);
        match &entity {
            Some(ent) => {
                scale = crate::anim::entity_scale(ent);
                let a = ent.anim.as_ref();
                match a.and_then(|a| a.graph.as_deref()) {
                    Some(gp) => {
                        graph_used = gp.graph.clone();
                        if let Some(graph) = set.graph(&gp.graph) {
                            let mut sc = Scratch::default();
                            let timing = Timing { anchor: a.expect("graph").start.unwrap_or(0.0), speed: a.expect("graph").speed };
                            let now = aplay::state_at(Graphed { set: &set, graph, scale }, gp, timing, e.time_s(), &mut sc);
                            if let Some(top) = now.first().and_then(|l| l.stack.last()) {
                                state_list.push((top.state.clone(), gp.params.clone()));
                            }
                        }
                    }
                    None => {
                        if let Some(a) = a {
                            clip_list.push(a.clip.clone());
                        }
                    }
                }
            }
            None => {
                clip_list = clips.unwrap_or_else(|| set.clips().map(|(_, c)| c.name.clone()).collect());
                if let Some(graph) = set.graph(graph_name) {
                    let subjects = states.unwrap_or_else(|| graph.layers[0].states.iter().map(|s| StateSubject { state: s.name.clone(), params: None }).collect());
                    for s in subjects {
                        let p = params_for(graph, s.params.as_ref(), Some(&s.state))?;
                        state_list.push((s.state, p));
                    }
                } else if states.is_some() || !transitions.is_empty() {
                    return Err(error("unknown_graph", format!("{source} has no graph '{graph_name}' (graphs: {})", set.graphs().map(|(n, _)| n).collect::<Vec<_>>().join(", "))));
                }
            }
        }
        if let Some(c) = clip_list.iter().find(|c| set.id(c).is_none()) {
            return Err(error("unknown_clip", format!("{source} has no clip '{c}'")));
        }
        let mut todo: VecDeque<Subject> = clip_list.iter().cloned().map(Subject::Clip).collect();
        let mut n_transitions = 0;
        if let Some(graph) = set.graph(&graph_used) {
            todo.extend(state_list.iter().cloned().map(|(s, p)| Subject::State(s, p)));
            for t in &transitions {
                let from = params_for(graph, Some(&t.from), None)?;
                let to = params_for(graph, Some(&t.to), None)?;
                todo.push_back(Subject::Transition(from, to, t.settle_s));
                n_transitions += 1;
            }
        }
        let entity = entity.map(|ent| e.world.path_of(ent.id));
        Ok(CheckJob { source, entity, src, rules, rig, graph: graph_used, scale, todo, counts: (clip_list.len(), state_list.len(), n_transitions.max(transitions.len())), report: Report::default(), max_checks })
    }

    /// Checks the next subject; `Ok(true)` once none is left.
    fn next(&mut self) -> Result<bool, ToolOutput> {
        let Some(subject) = self.todo.pop_front() else { return Ok(true) };
        let set = &self.src.set;
        let mesh = self.src.built.model.lods.first();
        match subject {
            Subject::Clip(c) => {
                let id = set.id(&c).ok_or_else(|| error("unknown_clip", format!("{} has no clip '{c}'", self.source)))?;
                let r = checks::check_clip(set, &self.rig, id, &self.rules, mesh);
                self.report.notes.extend(r.notes);
                self.report.skipped.extend(r.skipped);
                self.report.checks.extend(r.checks);
            }
            Subject::State(state, params) => {
                let graph = set.graph(&self.graph).ok_or_else(|| error("unknown_graph", format!("{} has no graph '{}'", self.source, self.graph)))?;
                let g = Graphed { set, graph, scale: self.scale };
                let r = checks::check_state(g, &self.rig, &self.graph, &state, &params, 3.0, &self.rules, mesh).map_err(|e| anim_error(&e, "states"))?;
                self.report.notes.extend(r.notes);
                self.report.skipped.extend(r.skipped);
                self.report.checks.extend(r.checks);
            }
            Subject::Transition(from, to, settle_s) => {
                let graph = set.graph(&self.graph).ok_or_else(|| error("unknown_graph", format!("{} has no graph '{}'", self.source, self.graph)))?;
                let g = Graphed { set, graph, scale: self.scale };
                let r = checks::check_transition(g, &self.rig, &self.graph, &from, &to, settle_s, &self.rules, mesh);
                self.report.notes.extend(r.notes);
                self.report.skipped.extend(r.skipped);
                self.report.checks.extend(r.checks);
            }
        }
        Ok(self.todo.is_empty())
    }

    fn answer(&self) -> ToolOutput {
        let mut out = self.report.to_json(self.max_checks);
        out.set("recipe", Json::from(self.source.as_str()));
        if let Some(p) = &self.entity {
            out.set("entity", Json::from(p.as_str()));
        }
        let (c, s, t) = self.counts;
        out.set("subjects", Json::obj([("clips", Json::from(c)), ("states", Json::from(s)), ("transitions", Json::from(t))]));
        out.set("counts", Json::obj([("checks", Json::from(self.report.checks.len())), ("failed", Json::from(self.report.failures().count()))]));
        out.set("rules", self.rules.to_json());
        if !self.src.problems.is_empty() {
            out.set("asset_problems", Json::arr(self.src.problems.iter().map(|p| Json::from(p.as_str()))));
        }
        ToolOutput::text(out.to_string())
    }

    /// Every check, on a worker: stops early (answering `cancelled`) once `cancel` is set.
    fn run_until(mut self, cancel: &crate::workers::Cancel) -> ToolOutput {
        loop {
            if cancel.is_set() {
                return error("cancelled", "the session closed; the checks stopped");
            }
            match self.next() {
                Ok(true) => return self.answer(),
                Ok(false) => {}
                Err(out) => return out,
            }
        }
    }

    /// Every check at once (an entity filmstrip checks the one state its entity plays).
    pub(super) fn run(mut self) -> ToolOutput {
        loop {
            match self.next() {
                Ok(true) => return self.answer(),
                Ok(false) => {}
                Err(out) => return out,
            }
        }
    }
}


/// Where a filmstrip's sheet goes when its tiles are done.
struct Sheet {
    tile: u32,
    label_h: u32,
    sw: u32,
    sh: u32,
    pixels: Vec<u8>,
}

impl Sheet {
    fn new(tile: u32, cols: u32, rows: u32) -> Sheet {
        let label_h = 2 * film::CHAR_H + 6;
        let tile = fit_tile(tile, cols, rows, label_h);
        let (sw, sh) = (cols * tile, rows * (tile + label_h));
        let mut pixels = vec![0u8; (sw * sh * 4) as usize];
        film::fill(&mut pixels, sw, 0, 0, sw, sh, [14, 17, 26, 255]);
        Sheet { tile, label_h, sw, sh, pixels }
    }
}

/// Where a worker's reports of a filmstrip's rows land (by row): filled on the engine thread
/// when the worker's job returns, taken by the step that waits for them.
type RowReports = std::rc::Rc<std::cell::RefCell<Option<Result<Vec<(usize, Report)>, String>>>>;

/// Where a worker's answer of an entity's motion check lands, the same way.
type CheckAnswer = std::rc::Rc<std::cell::RefCell<Option<ToolOutput>>>;

/// A recipe filmstrip: rows of clips, states and transitions on the neutral stage.
pub(super) struct FilmJob {
    source: String,
    graph: String,
    src: Source,
    rules: MotionRules,
    rig: String,
    scale: f32,
    n: usize,
    tile: u32,
    with_checks: bool,
    rows_in: VecDeque<Row>,
    film: Vec<FilmRow>,
    /// Rows posed whose checks are still to run. They run on a worker, all of them in one job
    /// (a row's check takes tens of ms: it was a step of its own on the engine thread, 31 ms
    /// for one state of a Sepulcra creature, past the render budget and a late window frame).
    checks_todo: VecDeque<(usize, Row)>,
    /// The worker's reports (by row), once its job returned; `Some` while they are awaited.
    checks: Option<RowReports>,
    /// The checks were asked for and did not run (their worker job failed): said in the
    /// answer and on the sheet, never shown as a pass.
    checks_error: Option<String>,
    sheet: Option<Sheet>,
    /// Each row's framing (centre, radius) and the closest one's radius.
    fits: Vec<([f32; 3], f32)>,
    closest: f32,
    /// The tile being rendered: (row, frame).
    at: (usize, usize),
    tiles: Vec<Json>,
    lumas: Vec<Json>,
    out_rows: Vec<Json>,
    dark: Vec<String>,
    model: Vec<specula_anim::math::Affine>,
    skin: Vec<specula_anim::math::Affine>,
    session: SessionInfo,
    call: u64,
    pin: u64,
}

const FOV: f32 = 30.0;

impl FilmJob {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(e: &mut Engine, source: &str, seed: Option<u64>, graph_name: &str, rows: Vec<Row>, frames: u32, tile: u32, scale: Option<f32>, with_checks: bool, session: &SessionInfo, call: u64) -> Result<FilmJob, ToolOutput> {
        let src = e.anim_source(source, seed)?;
        let rules = e.motion_rules(source)?;
        let rows: Vec<Row> = if rows.is_empty() { src.set.clips().take(MAX_ROWS).map(|(_, c)| Row::Clip(c.name.clone())).collect() } else { rows };
        let n = frames.max(2) as usize;
        if rows.len() * n > MAX_RENDERS {
            return Err(error("too_many_tiles", format!("{} rows of {n} frames is {} tiles; at most {MAX_RENDERS} per call (fewer rows or frames)", rows.len(), rows.len() * n)));
        }
        let pin = PIN_KEYS.fetch_add(1, Ordering::Relaxed);
        e.pin_for_job(pin, &session.id, src.built.id);
        Ok(FilmJob {
            source: source.to_owned(),
            graph: graph_name.to_owned(),
            rig: stem_of(source),
            src,
            rules,
            scale: scale.unwrap_or(1.0),
            n,
            tile,
            with_checks,
            rows_in: rows.into(),
            film: Vec::new(),
            checks_todo: VecDeque::new(),
            checks: None,
            checks_error: None,
            sheet: None,
            fits: Vec::new(),
            closest: f32::MAX,
            at: (0, 0),
            tiles: Vec::new(),
            lumas: Vec::new(),
            out_rows: Vec::new(),
            dark: Vec::new(),
            model: Vec::new(),
            skin: Vec::new(),
            session: session.clone(),
            call,
            pin,
        })
    }

    /// Sends the posed rows' motion checks to a worker ([`row_report`], every row in one job).
    /// Its return, on the engine thread at a later pass, leaves the reports for the step that
    /// waits for them.
    fn start_checks(&mut self, e: &mut Engine) {
        let rows = std::mem::take(&mut self.checks_todo);
        let (built, set) = (Arc::clone(&self.src.built), Arc::clone(&self.src.set));
        let (graph, rig, rules, scale) = (self.graph.clone(), self.rig.clone(), self.rules.clone(), self.scale);
        let slot: RowReports = std::rc::Rc::default();
        let landed = std::rc::Rc::clone(&slot);
        let job = crate::workers::Offload::engine(crate::workers::JobKind::AnimCheck).class(schedule::Class::Big);
        let work = move |_: &crate::workers::Cancel| rows.iter().map(|(i, row)| (*i, row_report(&set, &built, &graph, &rig, &rules, scale, row))).collect::<Vec<_>>();
        // (A job that failed leaves no reports, and says so: the sheet then says the checks
        // did not run. It never reads as a pass.)
        let then = move |_: &mut Engine, r: Result<Vec<(usize, Report)>, crate::workers::Failed>| *landed.borrow_mut() = Some(r.map_err(|f| format!("their job failed on its worker: {f:?}")));
        if e.offload(job, work, then).is_err() {
            *slot.borrow_mut() = Some(Err("no worker took their job".to_owned()));
        }
        self.checks = Some(slot);
    }
}

/// A filmstrip row's motion checks ([`FilmJob::pose_row`] validated the row): no engine state,
/// so it runs on a worker.
fn row_report(set: &AnimSet, built: &models::Built, graph_name: &str, rig: &str, rules: &MotionRules, scale: f32, row: &Row) -> Report {
    #[cfg(test)]
    tests::CHECKED_ON.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(std::thread::current().name().unwrap_or("unnamed").to_owned());
    #[cfg(test)]
    assert!(!tests::FAIL_CHECKS.load(std::sync::atomic::Ordering::SeqCst), "this test's check job fails on its worker");
    let mesh = built.model.lods.first();
    {
        match row {
            Row::Clip(name) => set.id(name).map(|id| checks::check_clip(set, rig, id, rules, mesh)).unwrap_or_default(),
            Row::State(st) => {
                let Some(graph) = set.graph(graph_name) else { return Report::default() };
                let Ok(params) = params_for(graph, st.params.as_ref(), Some(&st.state)) else { return Report::default() };
                let g = Graphed { set, graph, scale };
                checks::check_state(g, rig, graph_name, &st.state, &params, 3.0, rules, mesh).unwrap_or_default()
            }
            Row::Transition(tr) => {
                let Some(graph) = set.graph(graph_name) else { return Report::default() };
                let (Ok(from), Ok(to)) = (params_for(graph, Some(&tr.from), None), params_for(graph, Some(&tr.to), None)) else { return Report::default() };
                let g = Graphed { set, graph, scale };
                checks::check_transition(g, rig, graph_name, &from, &to, tr.settle_s, rules, mesh)
            }
        }
    }
}

impl FilmJob {

    /// A row's poses (CPU), so a bad row fails before any rendering (its checks come later).
    fn pose_row(&self, row: &Row) -> Result<FilmRow, ToolOutput> {
        let (set, n, source, graph_name, rig) = (&self.src.set, self.n, &self.source, &self.graph, &self.rig);
        Ok(match row {
            Row::Clip(name) => {
                let Some(id) = set.id(name) else { return Err(error("unknown_clip", format!("{source} has no clip '{name}'"))) };
                let c = set.clip(id);
                let span = if c.looping == LoopMode::Loop { n as f32 } else { (n - 1) as f32 };
                let times: Vec<f64> = (0..n).map(|k| (c.duration * k as f32 / span) as f64).collect();
                let poses = times
                    .iter()
                    .map(|&t| {
                        let mut p = set.skeleton.rest_pose();
                        blend::sample(&set.skeleton, c, set.track_bones(id), t as f32, blend::Base::Rest, &mut p);
                        p
                    })
                    .collect();
                let report = None;
                let lift = vec![0.0; times.len()];
                FilmRow { label: format!("{} {:.2}S {}", c.name, c.duration, c.looping.name()), subject: format!("{rig}/{}", c.name), times, poses, report, lift }
            }
            Row::State(s) => {
                let Some(graph) = set.graph(graph_name) else { return Err(error("unknown_graph", format!("{source} has no graph '{graph_name}'"))) };
                let params = params_for(graph, s.params.as_ref(), Some(&s.state))?;
                if graph.layers[0].state(&s.state).is_none() {
                    return Err(error("unknown_state", format!("graph '{graph_name}' has no state '{}'", s.state)));
                }
                let g = Graphed { set, graph, scale: self.scale };
                let play = held_play(graph_name, &s.state, &params);
                let timing = Timing { anchor: 0.0, speed: 1.0 };
                let mut sc = Scratch::default();
                let rate = aplay::state_at(g, &play, timing, 0.0, &mut sc)[0].stack.last().map_or(1.0, |e| e.rate).max(1e-3);
                let cycle = (1.0 / rate).min(10.0);
                let times: Vec<f64> = (0..n).map(|k| cycle * k as f64 / n as f64).collect();
                let mut player = GraphPlayer::new();
                let poses = times.iter().map(|&t| player.evaluate(g, &play, timing, t, &Surroundings::default()).clone()).collect();
                let report = None;
                let shown: Vec<String> = params.iter().map(|(n, v)| format!("{n}={}", short(v))).collect();
                let lift: Vec<f32> = times.iter().map(|&t| aplay::root_motion(g, &play, timing, 0.0, t, &mut sc)[1]).collect();
                FilmRow { label: format!("{}.{} {}", graph_name, s.state, shown.join(" ").replace('"', "")), subject: format!("{rig}/{graph_name}.{}", s.state), times, poses, report, lift }
            }
            Row::Transition(tr) => {
                let Some(graph) = set.graph(graph_name) else { return Err(error("unknown_graph", format!("{source} has no graph '{graph_name}'"))) };
                let from = params_for(graph, Some(&tr.from), None)?;
                let to = params_for(graph, Some(&tr.to), None)?;
                let g = Graphed { set, graph, scale: self.scale };
                let mut before = GraphPlay::new(graph_name);
                for (k, v) in &from {
                    before.set_param(k, v.clone());
                }
                let t0 = Timing { anchor: 0.0, speed: 1.0 };
                let ts = tr.settle_s as f64;
                let mut sc = Scratch::default();
                let (mut after, _) = aplay::settle(g, &before, t0, ts, &mut sc);
                for (k, v) in &to {
                    after.set_param(k, v.clone());
                }
                let t1 = Timing { anchor: ts, speed: 1.0 };
                let blend_s = graph.layers.iter().flat_map(|l| l.transitions.iter().map(|t| t.blend)).fold(0.0f32, f32::max).min(2.0) as f64;
                let (w0, w1) = (ts - 0.15, ts + blend_s + 0.25);
                let times: Vec<f64> = (0..n).map(|k| w0 + (w1 - w0) * k as f64 / (n - 1) as f64).collect();
                let mut player = GraphPlayer::new();
                let poses = times
                    .iter()
                    .map(|&t| if t < ts { player.evaluate(g, &before, t0, t, &Surroundings::default()).clone() } else { player.evaluate(g, &after, t1, t, &Surroundings::default()).clone() })
                    .collect();
                let report = None;
                let name_of = |p: &GraphPlay, tm: Timing, t: f64, sc: &mut Scratch| aplay::state_at(g, p, tm, t, sc)[0].stack.last().map(|e| e.state.clone()).unwrap_or_default();
                let (a, b) = (name_of(&before, t0, ts, &mut sc), name_of(&after, t1, w1, &mut sc));
                FilmRow { label: format!("{graph_name}.{a}->{b}, switched at {:.2}S", ts), subject: format!("{rig}/{graph_name}.{a}->{b}"), times, poses, report, lift: vec![0.0; n] }
            }
        })
    }

    /// Every row's poses fitted (side view, from the creature's left). Each row is framed on its
    /// own (a death lying 7 m long would shrink every other row to a speck); a row framed wider
    /// than the closest one is labelled with its scale, so sizes still compare.
    fn lay_out(&mut self) {
        let skel = &self.src.set.skeleton;
        for row in &self.film {
            let mut lo = [f32::MAX; 3];
            let mut hi = [f32::MIN; 3];
            for (k, p) in row.poses.iter().enumerate() {
                skel.model_space(p, &mut self.model);
                for (b, m) in self.model.iter().enumerate() {
                    let tail = m.apply_point(specula_anim::math::math3::sub(skel.tails[b], skel.heads[b]));
                    for q in [m.t, tail] {
                        let q = [q[0], q[1] + row.lift[k], q[2]];
                        for i in 0..3 {
                            lo[i] = lo[i].min(q[i]);
                            hi[i] = hi[i].max(q[i]);
                        }
                    }
                }
            }
            lo[1] = lo[1].min(0.0);
            let centre = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5];
            // Joints and bone ends lie inside the mesh: a margin for its skin.
            let radius = 0.58 * specula_anim::math::math3::length([hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]) + 0.1;
            self.fits.push((centre, radius));
        }
        self.closest = self.fits.iter().map(|f| f.1).fold(f32::MAX, f32::min);
        self.sheet = Some(Sheet::new(self.tile, self.n as u32, self.film.len() as u32));
    }

    /// Renders tile `self.at` into the sheet; after a row's last tile, its labels and facts.
    fn render_tile(&mut self, e: &mut Engine) -> Result<(), ToolOutput> {
        let (ri, k) = self.at;
        let sheet = self.sheet.as_mut().expect("laid out");
        let (tile, label_h, sw) = (sheet.tile, sheet.label_h, sheet.sw);
        let row = &self.film[ri];
        let y0 = ri as u32 * (tile + label_h);
        let (centre, radius) = self.fits[ri];
        let eye = film::frame_eye(centre, radius, 90.0, 12.0, FOV);
        let skel = &self.src.set.skeleton;
        skel.model_space(&row.poses[k], &mut self.model);
        skel.skin_matrices(&self.model, &mut self.skin);
        let mut draws = Vec::new();
        let mut bones = Vec::new();
        if let Some(gm) = e.meshes.get(Shape::Quad) {
            let g = Mat4::from_trs(Vec3::ZERO, specula_core::math::Quat::IDENTITY, Vec3::new(40.0, 1.0, 40.0));
            let mut d = DrawItem::new(gm, g.to_cols_array(), [0x30 as f32 / 255.0, 0x35 as f32 / 255.0, 0x3d as f32 / 255.0, 1.0]);
            d.surface = specula_gpu::Surface { roughness: 0.9, specular: 0.05, ..specula_gpu::Surface::default() };
            draws.push(d);
        }
        let place = Mat4::from_trs(Vec3::new(0.0, row.lift[k], 0.0), specula_core::math::Quat::IDENTITY, Vec3::new(1.0, 1.0, 1.0));
        e.models.posed_draws(&mut e.gpu, &self.src.built, &self.skin, &place, &mut bones, &mut draws).map_err(|m| error("render_unavailable", m))?;
        let x0 = k as u32 * tile;
        e.film_tile(Vec3::new(eye[0], eye[1], eye[2]), Vec3::new(centre[0], centre[1], centre[2]), FOV, &draws, &bones, tile, &mut sheet.pixels, sw, x0, y0).map_err(ToolOutput::error)?;
        let l = film::mean_luma(&sheet.pixels, sw, x0 + tile / 4, y0 + tile / 4, tile / 2, tile / 2);
        if l < DARK_LUMA {
            self.dark.push(format!("{} frame {k}", row.subject));
        }
        self.lumas.push(round(l as f64, 3));
        film::draw_text(&mut sheet.pixels, sw, x0 + 3, y0 + 3, &format!("{:.2}", row.times[k]), [200, 200, 190]);
        self.tiles.push(Json::arr([x0, y0, tile, tile].map(Json::from)));
        if k + 1 < row.poses.len() {
            self.at = (ri, k + 1);
            return Ok(());
        }
        // Labels: the subject, and the checks that failed (or "checks ok", with what the rules
        // exempt it from).
        let scale = self.closest / radius;
        let mut label = if scale < 0.995 { format!("{}  SCALE {scale:.2}X", row.label) } else { row.label.clone() };
        let rise = row.lift.iter().fold(0.0f32, |m, l| m.max(l.abs()));
        if rise > 0.01 {
            label.push_str(&format!("  ROOT RISE {rise:.2}M SHOWN"));
        }
        film::draw_text(&mut sheet.pixels, sw, 4, y0 + tile + 2, &label, [230, 226, 214]);
        // (Checks that were asked for and did not run are said on the sheet, in amber: an
        // empty verdict in green would read as a pass.)
        let unchecked = self.checks_error.is_some();
        let verdict = if unchecked { "CHECKS DID NOT RUN".to_owned() } else { row.report.as_ref().map(verdict_of).unwrap_or_default() };
        let colour = if unchecked {
            [240, 200, 90]
        } else if row.report.as_ref().is_some_and(|r| !r.passed()) {
            [255, 120, 100]
        } else {
            [140, 220, 160]
        };
        film::draw_text(&mut sheet.pixels, sw, 4, y0 + tile + 4 + film::CHAR_H, &verdict, colour);
        let mut j = Json::obj([
            ("subject", Json::from(row.subject.as_str())),
            ("label", Json::from(row.label.as_str())),
            ("verdict", Json::from(verdict.as_str())),
            ("times_s", Json::arr(row.times.iter().map(|t| round(*t, 4)))),
            ("tiles", Json::Arr(std::mem::take(&mut self.tiles))),
            ("luma", Json::Arr(std::mem::take(&mut self.lumas))),
            ("framed_radius_m", round(radius as f64, 3)),
            ("scale", round(scale as f64, 3)),
            ("root_rise_m", Json::arr(row.lift.iter().map(|l| round(*l as f64, 3)))),
        ]);
        if let Some(r) = &row.report {
            j.set("checks", r.to_json(12));
        }
        self.out_rows.push(j);
        self.at = (ri + 1, 0);
        Ok(())
    }

    fn finish(&mut self, e: &mut Engine, reply: &jobs::Reply) -> Step {
        e.studio_done(self.pin);
        let failed: usize = self.film.iter().filter_map(|r| r.report.as_ref()).map(|r| r.failures().count()).sum();
        let sheet = self.sheet.take().expect("laid out");
        let mut packet = Json::obj([
            ("schema", Json::from(sight::SCHEMA)),
            ("kind", Json::from("anim_filmstrip")),
            ("recipe", Json::from(self.source.as_str())),
            ("view", Json::from("side (from the model's left, +X), 12 deg up, neutral stage with a ground plane at y = 0")),
            ("scale", Json::from("each row framed on its own; rows[].scale (and the label, when under 1) is its size against the closest-framed row")),
            ("frames", Json::from(self.n)),
            ("tile", Json::from(sheet.tile)),
            ("rows", Json::Arr(std::mem::take(&mut self.out_rows))),
            ("checks_failed", Json::from(failed)),
            ("rules", self.rules.to_json()),
        ]);
        if let Some(why) = &self.checks_error {
            // No result to give: not 0 failures.
            packet.set("checks_failed", Json::Null);
            packet.set("checks_error", Json::obj([("error", Json::from("worker_failed")), ("message", Json::from(format!("the motion checks did not run ({why}); the sheet is made without them: call again")))]));
        }
        if !self.dark.is_empty() {
            packet.set("warnings", Json::arr([Json::from(format!("too dark to judge (mean luma under {DARK_LUMA}): {}", self.dark.iter().take(8).cloned().collect::<Vec<_>>().join(", ")))]));
        }
        e.film_finish(&self.session, Answer { reply: reply.clone(), call: self.call }, sheet, packet);
        Step::Handed
    }
}

impl StepJob for FilmJob {
    fn kind(&self) -> &'static str {
        "anim_filmstrip"
    }

    fn step(&mut self, e: &mut Engine, reply: &jobs::Reply) -> Step {
        if let Some(row) = self.rows_in.pop_front() {
            let _z = specula_core::profile::zone("film.pose_row");
            return match self.pose_row(&row) {
                Ok(r) => {
                    self.film.push(r);
                    if self.with_checks {
                        self.checks_todo.push_back((self.film.len() - 1, row));
                    }
                    Step::More
                }
                Err(out) => {
                    e.studio_done(self.pin);
                    Step::Done(out)
                }
            };
        }
        if !self.checks_todo.is_empty() {
            // Every row is posed (a bad row has failed by now): their checks go to a worker.
            self.start_checks(e);
            return Step::More;
        }
        if self.sheet.is_none() {
            let _z = specula_core::profile::zone("film.lay_out");
            self.lay_out();
            return Step::More;
        }
        if let Some(slot) = &self.checks {
            // A row's verdict is drawn with its tiles: the reports come first.
            let Some(reports) = slot.borrow_mut().take() else { return Step::Wait };
            match reports {
                Ok(reports) => {
                    for (i, report) in reports {
                        self.film[i].report = Some(report);
                    }
                }
                Err(why) => self.checks_error = Some(why),
            }
            self.checks = None;
            return Step::More;
        }
        if self.at.0 < self.film.len() {
            let _z = specula_core::profile::zone("film.render_tile");
            return match self.render_tile(e) {
                Ok(()) => Step::More,
                Err(out) => {
                    e.studio_done(self.pin);
                    Step::Done(out)
                }
            };
        }
        let _z = specula_core::profile::zone("film.finish");
        self.finish(e, reply)
    }
}

/// Why an entity cannot be filmed yet, if it cannot: its model is still being built, or is
/// built and waits for the pipelines it is drawn with (sight captures wait for both; a
/// filmstrip says so and is asked again).
fn not_yet_filmable(building: bool, waiting: bool) -> Option<&'static str> {
    match (building, waiting) {
        (true, _) => Some("is still building"),
        (false, true) => Some("is built and waits for the pipelines it is drawn with"),
        (false, false) => None,
    }
}

/// An entity filmstrip: its play over time in the world, from three views.
pub(super) struct EntityFilmJob {
    id: u64,
    /// The world generation it began in: a load makes `id` name another entity.
    generation: u64,
    path: String,
    entity: crate::world::Entity,
    times: Vec<f64>,
    t0: f64,
    window_s: f32,
    with_checks: bool,
    /// The entity's motion check, run on a worker: its answer, once it returned (`Some` from
    /// the moment it was started).
    check: Option<CheckAnswer>,
    views: [(f32, f32, &'static str, Vec3, f32); 3],
    yaw: f32,
    radius: f32,
    sheet: Sheet,
    at: (usize, usize),
    tiles: Vec<Json>,
    lumas: Vec<Json>,
    rows: Vec<Json>,
    dark: Vec<String>,
    session: SessionInfo,
    call: u64,
}

impl EntityFilmJob {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(e: &mut Engine, key: &EntityKey, frames: u32, tile: u32, window_s: f32, with_checks: bool, session: &SessionInfo, call: u64) -> Result<EntityFilmJob, ToolOutput> {
        let id = e.world.resolve(key).map_err(|err| world_error(&err))?;
        let path = e.world.path_of(id);
        let Some(ent) = e.world.get(id).cloned() else { return Err(error("not_found", "gone")) };
        if ent.anim.is_none() {
            return Err(error("not_animated", format!("{path} has no anim to film")));
        }
        // A model still building has no bounds to frame and nothing to draw: filmed then, the
        // sheet was an empty floor at the entity's feet, with "CHECKS OK" under it.
        let building = ent.resolved_model().is_some_and(|r| r.state == crate::world::ModelState::Building);
        if let Some(why) = not_yet_filmable(building, e.models.waiting(&ent)) {
            return Err(error("model_building", format!("{path}'s model {why}; call again in a moment")));
        }
        // The game brings its presentation up to date first (as for captures).
        let _ = e.before_capture();
        let n = frames.max(2) as usize;
        let t0 = e.time_s();
        let times: Vec<f64> = (0..n).map(|k| t0 + window_s as f64 * k as f64 / (n - 1) as f64).collect();
        let (lo, hi) = capture::subtree_bounds(&e.world, id).unwrap_or((ent.world_position(), ent.world_position()));
        let centre = (lo + hi) * 0.5;
        let radius = ((hi - lo).length() * 0.5).max(0.5) * 1.15;
        // The feet: the lowest third of the body, from the front and above knee-high clutter
        // (fences, rails), so a foot on a step and one below it both show.
        let feet_h = (hi.y - lo.y) * 0.34;
        let feet_centre = Vec3::new(centre.x, lo.y + feet_h * 0.5, centre.z);
        let feet_radius = ((hi.x - lo.x).max(hi.z - lo.z) * 0.5).max(feet_h).max(0.45) * 1.25;
        // Along its way (lanes run between raised blocks), high enough to see over them; then the
        // feet. Each view is lit from the camera too (the world's night leaves a creature's front
        // in the dark).
        let views = [(35.0f32, 24.0f32, "front quarter", centre, radius), (-145.0, 24.0, "back quarter", centre, radius), (8.0, 30.0, "feet (front)", feet_centre, feet_radius)];
        // The entity's own facing: views turn with it.
        let yaw = {
            let m = ent.model();
            let f = m.transform_point(Vec3::new(0.0, 0.0, 1.0)) - m.transform_point(Vec3::ZERO);
            f.x.atan2(f.z).to_degrees()
        };
        Ok(EntityFilmJob {
            id,
            generation: e.world_generation,
            path,
            entity: ent,
            times,
            t0,
            window_s,
            with_checks,
            check: None,
            views,
            yaw,
            radius,
            sheet: Sheet::new(tile, n as u32, 3),
            at: (0, 0),
            tiles: Vec::new(),
            lumas: Vec::new(),
            rows: Vec::new(),
            dark: Vec::new(),
            session: session.clone(),
            call,
        })
    }

    /// The entity is still the one it began filming (a load or save_read replaced the world:
    /// its id names another entity now, or none).
    fn same_entity(&self, e: &Engine) -> Result<(), ToolOutput> {
        if e.world_generation != self.generation {
            return Err(error("changed_during_job", format!("the world was replaced (world_load or save_read) while {} was filmed", self.path)));
        }
        Ok(())
    }

    fn render_tile(&mut self, e: &mut Engine) -> Result<(), ToolOutput> {
        self.same_entity(e)?;
        if e.world.get(self.id).is_none() {
            return Err(error("changed_during_job", format!("{} was deleted while it was filmed", self.path)));
        }
        let (vi, k) = self.at;
        let (az, el, name, c, r) = self.views[vi];
        let (tile, label_h, sw) = (self.sheet.tile, self.sheet.label_h, self.sheet.sw);
        let y0 = vi as u32 * (tile + label_h);
        let eye = film::frame_eye([c.x, c.y, c.z], r, az + self.yaw, el, 35.0);
        let eye = Vec3::new(eye[0], eye[1], eye[2]);
        let dist = (eye - c).length();
        let fill = specula_gpu::PointLight { position: [eye.x, eye.y, eye.z], color: [1.0, 0.95, 0.88], intensity: 0.7 * dist * dist, range: dist * 2.5 };
        let camera = Camera::new(eye, c, 35.0);
        let overlays = sight_overlay::Spec::default();
        let t = self.times[k];
        let opts = capture::ViewOpts { include_ui: false, lod: Some(0), time_s: t, overlays: &overlays, caption: None, ids: false, hud: true, fill: Some(fill) };
        let rend = e.render_view(camera, tile, tile, &opts).map_err(ToolOutput::error)?;
        let x0 = k as u32 * tile;
        let px = &mut self.sheet.pixels;
        film::blit(px, sw, x0, y0, &rend.rgba, tile, tile);
        // How bright the subject came out: its screen box (computed per view: the M4 final audit
        // found this reading a packet field that is no longer kept, so every tile measured its
        // middle), clipped to its own tile; else the tile's middle.
        let bx = rend.subjects.iter().find(|s| s.id == self.id).and_then(|s| s.screen).and_then(|b| clip_to_tile(b, tile));
        let l = match bx {
            Some(b) => film::mean_luma(px, sw, x0 + b[0], y0 + b[1], b[2], b[3]),
            None => film::mean_luma(px, sw, x0 + tile / 4, y0 + tile / 4, tile / 2, tile / 2),
        };
        if l < DARK_LUMA {
            self.dark.push(format!("{name} frame {k}"));
        }
        self.lumas.push(round(l as f64, 3));
        film::draw_text(px, sw, x0 + 3, y0 + 3, &format!("+{:.2}", t - self.t0), [200, 200, 190]);
        self.tiles.push(Json::arr([x0, y0, tile, tile].map(Json::from)));
        if k + 1 < self.times.len() {
            self.at = (vi, k + 1);
            return Ok(());
        }
        let scale = self.radius / r.max(1e-3);
        film::draw_text(px, sw, 4, y0 + tile + 2, &format!("{} {name}", self.path.rsplit('/').next().unwrap_or(&self.path)), [230, 226, 214]);
        film::draw_text(px, sw, 4, y0 + tile + 4 + film::CHAR_H, &format!("scale {scale:.2}x, lit from the camera"), [170, 175, 185]);
        self.rows.push(Json::obj([
            ("view", Json::from(name)),
            ("tiles", Json::Arr(std::mem::take(&mut self.tiles))),
            ("luma", Json::Arr(std::mem::take(&mut self.lumas))),
            ("framed_radius_m", round(r as f64, 3)),
            ("scale", round(scale as f64, 3)),
        ]));
        self.at = (vi + 1, 0);
        Ok(())
    }

    /// The entity's motion check, set up here (what it plays now is read from the world) and
    /// run on a worker; its answer lands for [`EntityFilmJob::finish`].
    fn start_check(&mut self, e: &mut Engine) {
        let slot: CheckAnswer = std::rc::Rc::default();
        let landed = std::rc::Rc::clone(&slot);
        match CheckJob::new(e, None, None, Some(EntityKey::Id(self.id)), "creature", None, None, Vec::new(), None, 12) {
            Err(out) => *slot.borrow_mut() = Some(out),
            Ok(job) => {
                let kind = crate::workers::JobKind::AnimCheck;
                let o = crate::workers::Offload::engine(kind).class(schedule::Class::Big);
                let then = move |_: &mut Engine, r: Result<ToolOutput, crate::workers::Failed>| *landed.borrow_mut() = Some(r.unwrap_or_else(|f| f.to_output(kind)));
                if e.offload(o, move |_| job.run(), then).is_err() {
                    *slot.borrow_mut() = Some(error("worker_failed", "no worker took the motion check; call again"));
                }
            }
        }
        self.check = Some(slot);
    }

    fn finish(&mut self, e: &mut Engine, reply: &jobs::Reply) -> Step {
        if let Err(out) = self.same_entity(e) {
            return Step::Done(out);
        }
        let id = self.id;
        let state = e.anim_state(&EntityKey::Id(id), Some(self.t0), self.window_s as f64);
        let state_json = state.content.iter().find_map(|c| match c {
            Content::Text(t) => Json::parse(t).ok(),
            _ => None,
        });
        let n = self.times.len();
        let tile = self.sheet.tile;
        let mut packet = Json::obj([
            ("schema", Json::from(sight::SCHEMA)),
            ("kind", Json::from("anim_filmstrip")),
            ("entity", Json::from(self.path.as_str())),
            ("times_s", Json::arr(self.times.iter().map(|t| round(*t, 4)))),
            ("frames", Json::from(n)),
            ("tile", Json::from(tile)),
            ("rows", Json::Arr(std::mem::take(&mut self.rows))),
            ("lighting", Json::from("the world's lights plus a fill light at each camera")),
            ("note", Json::from("the entity's play at future times in the world as it is now (a moving entity is filmed in place)")),
        ]);
        if let Some(s) = state_json {
            packet.set("state", s);
        }
        // The verdict (as on stage sheets): the state's checks, then the feet on the real ground.
        let mut verdict: Vec<String> = Vec::new();
        let mut failed = false;
        if self.with_checks {
            // (Run on a worker while the last step waited: `start_check`.)
            let check = self.check.take().and_then(|slot| slot.borrow_mut().take()).unwrap_or_else(|| error("worker_failed", "the motion check did not run; call again"));
            if let Some(Content::Text(t)) = check.content.first() {
                if let Ok(mut j) = Json::parse(t) {
                    if j.get("passed").and_then(Json::as_bool) == Some(true) {
                        let mut ex: Vec<String> = Vec::new();
                        for c in j.get("checks").and_then(Json::as_array).into_iter().flatten().filter(|c| c.get("exempt").and_then(Json::as_bool) == Some(true)) {
                            let name = c.get("check").and_then(Json::as_str).unwrap_or_default();
                            let n = match (name, c.get("bone").and_then(Json::as_str)) {
                                ("foot_sliding", Some(b)) => format!("{name}:{b}"),
                                _ => name.to_string(),
                            };
                            if !ex.contains(&n) {
                                ex.push(n);
                            }
                        }
                        let skipped: Vec<String> = j.get("skipped").and_then(Json::as_array).into_iter().flatten().filter_map(|s| s.as_str().map(|s| s.split(':').next().unwrap_or(s).to_string())).collect();
                        verdict.push(ok_verdict(&ex, &skipped));
                    } else if j.get("passed").is_some() {
                        failed = true;
                        let errs = j.get("errors").and_then(Json::as_array).into_iter().flatten().take(3);
                        let errs: Vec<String> = errs.map(|e| format!("FAIL {} {:.1}{}", e.get("check").and_then(Json::as_str).unwrap_or("?"), e.get("value").and_then(Json::as_f64).unwrap_or(0.0), e.get("unit").and_then(Json::as_str).unwrap_or(""))).collect();
                        verdict.push(errs.join("  "));
                    }
                    j.set("stage", Json::from("these checks play the entity's state on a flat stage; feet_in_world checks its feet on the world's own ground"));
                    packet.set("checks", j);
                }
            }
        }
        if let Some(f) = e.feet_in_world(&self.entity, &self.times) {
            if let Some(c) = f.get("check") {
                let ok = c.get("passed").and_then(Json::as_bool) == Some(true);
                failed |= !ok;
                verdict.push(format!("FEET ON GROUND {}", if ok { "OK".to_string() } else { format!("FAIL {:.1}CM", c.get("value").and_then(Json::as_f64).unwrap_or(0.0)) }));
            }
            packet.set("feet_in_world", f);
        }
        if !verdict.is_empty() {
            let v = verdict.join(", ");
            let colour = if failed { [255, 120, 100] } else { [140, 220, 160] };
            // Under the first row, after its scale note.
            film::draw_text(&mut self.sheet.pixels, self.sheet.sw, 4 + 36 * film::CHAR_W, tile + 4 + film::CHAR_H, &v, colour);
            packet.set("verdict", Json::from(v));
        }
        if !self.dark.is_empty() {
            packet.set("warnings", Json::arr([Json::from(format!("too dark to judge (mean luma under {DARK_LUMA}): {}", self.dark.iter().take(8).cloned().collect::<Vec<_>>().join(", ")))]));
        }
        let sheet = std::mem::replace(&mut self.sheet, Sheet { tile: 0, label_h: 0, sw: 0, sh: 0, pixels: Vec::new() });
        e.film_finish(&self.session, Answer { reply: reply.clone(), call: self.call }, sheet, packet);
        Step::Handed
    }
}

impl StepJob for EntityFilmJob {
    fn kind(&self) -> &'static str {
        "anim_filmstrip"
    }

    fn step(&mut self, e: &mut Engine, reply: &jobs::Reply) -> Step {
        if self.at.0 < self.views.len() {
            return match self.render_tile(e) {
                Ok(()) => Step::More,
                Err(out) => Step::Done(out),
            };
        }
        if self.with_checks {
            // The entity's motion check runs on a worker (it ran here, in the slice that
            // finishes the sheet: the same tens of milliseconds as a recipe filmstrip's rows).
            match &self.check {
                None => {
                    if let Err(out) = self.same_entity(e) {
                        return Step::Done(out);
                    }
                    self.start_check(e);
                    return Step::More;
                }
                Some(slot) if slot.borrow().is_none() => return Step::Wait,
                Some(_) => {}
            }
        }
        self.finish(e, reply)
    }
}

impl Engine {
    /// `anim_check` and `anim_filmstrip`: the job is set up now (refusals answered at once), then
    /// runs in steps.
    pub(crate) fn start_anim_job(&mut self, request: Request) {
        let Request { command: Command::Anim(call), session, reply, deadline, call: call_id, .. } = request else { unreachable!("only anim jobs come here") };
        let owner = jobs::JobOwner { name: self.swarm.agent_name(&session), key: self.swarm.key(&session) };
        let start = |class| StepStart { owner: owner.clone(), session: session.id.clone(), call: call_id, reply: reply.clone(), deadline, class };
        let job: Result<(Box<dyn StepJob>, schedule::Class), ToolOutput> = match call {
            AnimCall::Check { source, seed, key, graph, clips, states, transitions, scale, max_checks, interactions, sample_hz, duration_s } => {
                if !session.auth.world_scopes.is_empty() {
                    if let Some(ref k) = key {
                        if let Err(e) = self.check_entity_key_scope(&session.auth.world_scopes, k, "anim_check") {
                            let _ = reply.send(world_error(&e));
                            return;
                        }
                    }
                }
                if interactions {
                    let Some(k) = key else {
                        let _ = reply.send(error("invalid_argument", "'interactions': true requires an entity"));
                        return;
                    };
                    let job = match InteractionCheckJob::new(self, &k, &session.auth.world_scopes, sample_hz, duration_s, max_checks) {
                        Ok(job) => job,
                        Err(out) => {
                            let _ = reply.send(out);
                            return;
                        }
                    };
                    let kind = crate::workers::JobKind::AnimCheck;
                    let o = crate::workers::Offload::agent(kind, owner, &session.id, call_id).class(schedule::Class::Big);
                    let (theirs, refused) = (reply.clone(), reply.clone());
                    let offloaded = self.offload(
                        o,
                        move |cancel| {
                            let _ = theirs.send(job.run_until(cancel));
                        },
                        move |_, r| {
                            if let Err(f) = r {
                                let _ = reply.send(f.to_output(kind));
                            }
                        },
                    );
                    if let Err(e) = offloaded {
                        refused.refuse(&e);
                    }
                    return;
                }
                // The checks need nothing of the engine once their subjects are known: they run
                // on a worker, which answers (one state's three cycles took 30-80 ms of the
                // engine thread as a step).
                let job = match CheckJob::new(self, source, seed, key, &graph, clips, states, transitions, scale, max_checks) {
                    Ok(job) => job,
                    Err(out) => {
                        let _ = reply.send(out);
                        return;
                    }
                };
                let kind = crate::workers::JobKind::AnimCheck;
                let o = crate::workers::Offload::agent(kind, owner, &session.id, call_id).class(schedule::Class::Big);
                let (theirs, refused) = (reply.clone(), reply.clone());
                let offloaded = self.offload(o, move |cancel| {
                    let _ = theirs.send(job.run_until(cancel));
                }, move |_, r| {
                    if let Err(f) = r {
                        let _ = reply.send(f.to_output(kind));
                    }
                });
                if let Err(e) = offloaded {
                    refused.refuse(&e);
                }
                return;
            }
            AnimCall::Filmstrip { source, seed, key, graph, rows, frames, tile, window_s, scale, checks } => {
                // Its sheet goes to a worker: with no slot free it is refused before it renders.
                if let Err(e) = self.workers_room(&owner, call_id, u64::from(MAX_SHEET_PX) * u64::from(MAX_SHEET_PX) * 4) {
                    reply.refuse(&e);
                    return;
                }
                match (key, source) {
                    (Some(k), _) => EntityFilmJob::new(self, &k, frames, tile, window_s, checks, &session, call_id).map(|j| (Box::new(j) as Box<dyn StepJob>, schedule::Class::Render)),
                    (None, Some(src)) => FilmJob::new(self, &src, seed, &graph, rows, frames, tile, scale, checks, &session, call_id).map(|j| (Box::new(j) as Box<dyn StepJob>, schedule::Class::Render)),
                    (None, None) => Err(error("invalid_argument", "anim_filmstrip takes 'recipe' or the entity")),
                }
            }
            _ => unreachable!("only anim_check and anim_filmstrip are jobs"),
        };
        match job {
            Ok((job, class)) => self.step_job(start(class), job),
            Err(out) => {
                let _ = reply.send(out);
            }
        }
    }

    /// A filmstrip's sheet: numbered now, encoded and written (PNG and packet) on a worker, which
    /// answers.
    fn film_finish(&mut self, session: &SessionInfo, to: Answer, sheet: Sheet, mut packet: Json) {
        let png = self.next_capture_path();
        let frame = self.frames_captured;
        let (sw, sh) = (sheet.sw, sheet.sh);
        self.offload_capture(session, to, (sw, sh, sheet.pixels), png, "anim", move |png_bytes, saved, mut warnings| {
            let packet_path = saved.as_ref().map(|p| p.with_extension("json"));
            packet.set(
                "image",
                Json::obj([
                    ("width", Json::from(sw)),
                    ("height", Json::from(sh)),
                    ("png_bytes", Json::from(png_bytes.len())),
                    ("path", saved.as_ref().map(|p| p.display().to_string()).into()),
                    ("packet_path", packet_path.as_ref().map(|p| p.display().to_string()).into()),
                ]),
            );
            packet.set("frame", Json::from(frame));
            if let Some(p) = &packet_path {
                if let Err(e) = crate::disk::book().write(crate::disk::Category::Captures, "anim", p, packet.to_pretty().as_bytes(), crate::disk::Need::Agent) {
                    warnings.push(Json::from(format!("packet not saved to disk: {e}")));
                }
            }
            if !warnings.is_empty() {
                let mut all = packet.get("warnings").and_then(Json::as_array).map(<[Json]>::to_vec).unwrap_or_default();
                all.extend(warnings);
                packet.set("warnings", Json::Arr(all));
            }
            ToolOutput { content: vec![Content::Image { mime_type: "image/png".into(), data_base64: base64::encode(&png_bytes) }, Content::Text(packet.to_string())], is_error: false }
        });
    }
}

/// A subject's screen box `[x, y, w, h]` clipped to its `tile` (a square of that many pixels):
/// `None` when nothing of it is inside.
fn clip_to_tile(b: [u32; 4], tile: u32) -> Option<[u32; 4]> {
    if b[0] >= tile || b[1] >= tile {
        return None;
    }
    let (w, h) = (b[2].min(tile - b[0]), b[3].min(tile - b[1]));
    (w > 0 && h > 0).then_some([b[0], b[1], w, h])
}

#[cfg(test)]
mod tests {
    use super::clip_to_tile;
    use super::*;

    /// An entity whose model is building, or waits for its pipelines, is not filmed: the
    /// refusal says which. (Filmed then, the sheet showed an empty floor and "CHECKS OK".)
    #[test]
    fn an_entity_is_not_filmed_before_its_model_is_ready() {
        assert_eq!(not_yet_filmable(false, false), None);
        assert!(not_yet_filmable(true, false).is_some_and(|w| w.contains("building")));
        assert!(not_yet_filmable(true, true).is_some_and(|w| w.contains("building")));
        assert!(not_yet_filmable(false, true).is_some_and(|w| w.contains("pipelines")));
    }

    /// The threads a filmstrip row's checks ran on (tests only).
    pub(super) static CHECKED_ON: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    /// Tests that film run one at a time (they share [`CHECKED_ON`] and [`FAIL_CHECKS`]).
    static FILMING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    /// Tests only: a row's check panics on its worker (a check job that fails).
    pub(super) static FAIL_CHECKS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    /// Films two states of the shambler with checks, slice by slice as the engine does, taking
    /// workers' returns between slices. Returns the packet and how often the job waited.
    fn film_the_shambler(e: &mut Engine) -> (Json, usize) {
        // (As the engine does at its start: the pipelines a skinned model is drawn with.)
        e.gpu.prepare_variants(true, true).expect("pipelines");
        e.models.ready = e.gpu.pipeline_variants();
        let params = |act: &str| Some(Json::obj([("act", Json::from(act)), ("speed", Json::from(1.0))]));
        let rows = || {
            vec![
                Row::State(crate::anim_tools::StateSubject { state: "idle".into(), params: params("idle") }),
                Row::State(crate::anim_tools::StateSubject { state: "move".into(), params: params("move") }),
            ]
        };
        let session = crate::editor_engine::window_session();
        let (reply, answer) = crate::jobs::channel();
        let give_up = Instant::now() + std::time::Duration::from_secs(120);
        // (No entity uses the shambler here: its model is built first, as the tool says to.)
        let mut job = loop {
            match FilmJob::new(e, "recipes/shambler.json", None, "creature", rows(), 4, 64, None, true, &session, 0) {
                Ok(job) => break job,
                Err(out) => {
                    let building = out.content.iter().any(|c| matches!(c, Content::Text(t) if t.contains("model_building")));
                    assert!(building && Instant::now() < give_up, "the shambler films: {out:?}");
                    e.pump_builds(Some(std::time::Duration::from_millis(50)));
                }
            }
        };
        let mut waits = 0;
        let out = 'film: loop {
            assert!(Instant::now() < give_up, "the filmstrip never finished");
            match job.step(e, &reply) {
                Step::More => {}
                // Nothing to do until the worker's reports are in: its return is taken here,
                // between slices, as the engine's loop takes it between passes.
                Step::Wait => {
                    waits += 1;
                    e.pump_workers(None);
                    std::thread::yield_now();
                }
                Step::Done(out) => break 'film out,
                // The sheet is encoded on a worker, which answers.
                Step::Handed => loop {
                    assert!(Instant::now() < give_up, "the sheet was never answered");
                    e.pump_workers(None);
                    if let Ok(out) = answer.recv_timeout(std::time::Duration::from_millis(5)) {
                        break 'film out;
                    }
                },
            }
        };
        let text = out.content.iter().find_map(|c| match c {
            Content::Text(t) => Some(t.clone()),
            Content::Image { .. } => None,
        });
        let packet = Json::parse(&text.expect("a packet")).unwrap();
        assert!(!out.is_error, "{packet}");
        (packet, waits)
    }

    /// Performance pass, 2026-11-14: a filmstrip with checks ran each row's motion checks as a
    /// step on the engine thread (31 ms for one state of a Sepulcra creature: past the render
    /// budget, and the window frame it ran in came late). They run on a worker; the job waits
    /// for their reports without taking another slice, and the sheet has every row's verdict.
    #[test]
    fn a_filmstrips_checks_run_on_a_worker_and_the_job_waits_for_them() {
        let Some(mut e) = crate::workers::charge_tests::engine() else { return };
        let _one = FILMING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        CHECKED_ON.lock().unwrap().clear();
        let (packet, waits) = film_the_shambler(&mut e);
        // The job waited for the worker at least once (its return is only taken between
        // slices), and the checks ran on worker threads, never on this one.
        assert!(waits >= 1, "the reports were there before any worker could have returned them");
        let threads = CHECKED_ON.lock().unwrap().clone();
        assert!(threads.len() == 2 && threads.iter().all(|t| t.starts_with("specula-worker")), "the rows were checked on: {threads:?}");
        // Every row has its checks and its verdict on the sheet.
        let rows = packet.get("rows").and_then(Json::as_array).expect("rows");
        assert_eq!(rows.len(), 2);
        for row in rows {
            assert!(row.get("checks").is_some(), "{row}");
            assert!(row.get("verdict").and_then(Json::as_str).is_some_and(|v| !v.is_empty() && v != "CHECKS DID NOT RUN"), "{row}");
        }
        assert!(packet.get("checks_failed").and_then(Json::as_u64).is_some() && packet.get("checks_error").is_none(), "{packet}");
    }

    /// Review of m5-framezones: a check job that fails on its worker left every row without a
    /// report, and the sheet then read as a clean pass (no checks, 0 failed, a green verdict).
    /// It says the checks did not run, in the packet and on every row, and gives no count.
    #[test]
    fn checks_that_did_not_run_are_said_and_never_read_as_a_pass() {
        let Some(mut e) = crate::workers::charge_tests::engine() else { return };
        let _one = FILMING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        FAIL_CHECKS.store(true, std::sync::atomic::Ordering::SeqCst);
        let filmed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| film_the_shambler(&mut e)));
        FAIL_CHECKS.store(false, std::sync::atomic::Ordering::SeqCst);
        let (packet, _) = filmed.unwrap_or_else(|p| std::panic::resume_unwind(p));
        assert_eq!(packet.get("checks_failed"), Some(&Json::Null), "no count is given: {packet}");
        let error = packet.get("checks_error").expect("the packet says the checks did not run");
        assert_eq!(error.get("error").and_then(Json::as_str), Some("worker_failed"));
        for row in packet.get("rows").and_then(Json::as_array).expect("rows") {
            assert!(row.get("checks").is_none(), "{row}");
            assert_eq!(row.get("verdict").and_then(Json::as_str), Some("CHECKS DID NOT RUN"), "{row}");
        }
    }

    /// The M4 final audit: the subject's box is measured inside its own tile, never spilling
    /// into the next one (a box at x 200 of a 256 px tile is 56 px wide at most).
    #[test]
    fn a_screen_box_is_clipped_to_its_tile() {
        assert_eq!(clip_to_tile([10, 20, 100, 50], 256), Some([10, 20, 100, 50]));
        assert_eq!(clip_to_tile([200, 0, 120, 300], 256), Some([200, 0, 56, 256]));
        assert_eq!(clip_to_tile([256, 0, 10, 10], 256), None);
        assert_eq!(clip_to_tile([0, 0, 0, 10], 256), None);
    }

    /// Build item 4 of "The rolling check's limit" (docs/design/EXEMPLARIA.md, stage M):
    /// `anim_check` on a clip subject carries `rolling`'s notes (a generator rate capped under
    /// 48 keys/turn) and `skipped` lines (a wheel too fast to read) beside its `rolling` check
    /// line and detail fields.
    #[test]
    fn anim_check_carries_rollings_notes_and_skipped_wheels() {
        let style = specula_model::Style::parse(r##"{"style": "probe", "materials": {"a": {"color": "#888888"}}}"##).unwrap();
        let recipe = r#"{
            "recipe": 1, "name": "cart", "category": "machine",
            "rig": { "bones": [
                { "name": "root", "head": [0, 0, 0], "tail": [0, 0.1, 0] },
                { "name": "wheel_1l", "parent": "root", "head": [0.5, 0.3, 0], "tail": [0.6, 0.3, 0] },
                { "name": "wheel_1r", "parent": "root", "head": [-0.5, 0.002, 0], "tail": [-0.6, 0.002, 0] }
            ] },
            "parts": [
                { "name": "body", "material": "a", "bones": "root", "shape": { "op": "box", "size": [0.4, 0.2, 0.4] } }
            ]
        }"#;
        let model = specula_model::build(recipe, &specula_model::BuildParams::new(&style)).unwrap();
        let skel = specula_anim::Skeleton::from_rig(model.rig.as_ref().unwrap()).unwrap();
        // `wheel_1r` (r = 0.002 m) over 20 m in 2 s needs 1,591.5 turns (76,394 keys at 48/turn,
        // capped at 960 Hz with a clip note) and spins at 5,000 rad/s (too fast -> skipped);
        // `wheel_1l` (r = 0.3 m) is judged normally.
        let anims = r#"{
            "anims": 1, "rig": "cart",
            "clips": [{
                "name": "roll", "kind": "mechanism", "duration": 2.0, "loop": "once", "distance": 20.0,
                "wheels": [
                    { "bone": "wheel_1l", "radius": 0.3 },
                    { "bone": "wheel_1r", "radius": 0.002 }
                ]
            }]
        }"#;
        let set = Arc::new(AnimSet::load(anims, skel).unwrap());
        let built = Arc::new(models::Built {
            id: 1,
            model,
            content: 0,
            build_ms: 0.0,
            style: std::path::PathBuf::new(),
            anims: Some(Arc::clone(&set)),
            anim_note: None,
            textures: Vec::new(),
            materials: std::collections::BTreeMap::new(),
            warnings: Vec::new(),
        });
        let job = CheckJob {
            source: "recipes/cart.json".into(),
            entity: None,
            src: Source { built, set, problems: Vec::new() },
            rules: MotionRules::default(),
            rig: "cart".into(),
            graph: String::new(),
            scale: 1.0,
            todo: VecDeque::from([Subject::Clip("roll".into())]),
            counts: (1, 0, 0),
            report: Report::default(),
            max_checks: 40,
        };
        let out = job.run();
        assert!(!out.is_error, "{out:?}");
        let text = out.content.iter().find_map(|c| match c {
            Content::Text(t) => Some(t.as_str()),
            Content::Image { .. } => None,
        }).expect("text answer");
        let json = Json::parse(text).unwrap();
        let notes = json.get("notes").and_then(Json::as_array).expect("notes forwarded");
        assert!(notes.iter().any(|n| n.as_str().is_some_and(|s| s.starts_with("rolling: clip 'roll' "))), "clip note missing: {json}");
        let skipped = json.get("skipped").and_then(Json::as_array).expect("skipped forwarded");
        assert!(skipped.iter().any(|s| s.as_str().is_some_and(|t| t.contains("wheel_1r") && t.contains("not judged"))), "skipped wheel missing: {json}");
        let checks = json.get("checks").and_then(Json::as_array).expect("checks");
        let rolling = checks.iter().find(|c| c.get("check").and_then(Json::as_str) == Some("rolling")).expect("rolling check");
        assert_eq!(rolling.get("wheels_too_fast").and_then(Json::as_f64), Some(1.0), "{rolling}");
        assert_eq!(rolling.get("wheels_checked").and_then(Json::as_f64), Some(1.0), "{rolling}");
        for k in ["resolution_cm_s", "player_rotation_cm_s", "player_translation_cm_s"] {
            assert!(rolling.get(k).and_then(Json::as_f64).is_some(), "missing {k}: {rolling}");
        }
    }

    #[test]
    fn interaction_check_job_honors_cancel_and_merges_slices() {
        let job = InteractionCheckJob {
            subject_id: 1,
            subject_path: "/zone_a/hero".into(),
            actors: Vec::new(),
            library: None,
            sample_hz: 240.0,
            duration_s: 10.0,
            t0: 0.0,
            max_checks: 40,
        };
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let out = job.run_until_with(cancel, || true);
        assert!(out.is_error);
        let text = out.content.iter().find_map(|c| match c {
            Content::Text(t) => Some(t.as_str()),
            Content::Image { .. } => None,
        }).unwrap();
        assert!(text.contains("cancelled"), "{text}");
    }

    /// Clean Blind E2E #2 Finding #1: `anim_check { interactions: true }` must not falsely report
    /// `missing_target` (`gaze_angle_deg: 180`) when a newly spawned target entity's recipe has
    /// never been rendered or cached in `ModelLibrary` yet.
    #[test]
    fn interaction_check_job_builds_cold_uncached_target_off_thread() {
        let dir = std::env::temp_dir().join(format!(
            "specula-interact-cold-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("recipes")).unwrap();
        std::fs::write(
            dir.join("style.json"),
            r##"{"style": "cold_test", "materials": {"skin": {"color": "#c9a082"}}}"##,
        )
        .unwrap();
        let human_recipe = r##"{
            "recipe": 1,
            "name": "gazer",
            "category": "character",
            "rig": {
                "homo": {
                    "sex": "female",
                    "stature": 1.66,
                    "build": 0.0,
                    "age": 28,
                    "expressions_full": true
                }
            },
            "parts": [{
                "name": "body",
                "material": "skin",
                "shape": {
                    "op": "homo_body",
                    "sex": "female",
                    "stature": 1.66,
                    "build": 0.0,
                    "age": 28,
                    "subdiv": 0,
                    "expressions_full": true,
                    "colors": { "skin": "#c9a082" }
                }
            }]
        }"##;
        std::fs::write(dir.join("recipes/gazer.json"), human_recipe).unwrap();

        let shared_lib = Arc::new(crate::models::SharedLibrary::new(crate::models::Library::new(&dir, None)));
        // Neither actor has ever been built or cached in `shared_lib` (`lib.built(...)` is None).
        let spec = crate::world::ModelSpec::new("recipes/gazer.json");
        assert_eq!(shared_lib.lock().counts().1, 0, "library build cache must start completely cold");

        let make_actor = |entity_id: u64, label: &str, t: [f32; 3], interactions: Vec<specula_anim::interact::InteractionContract>| {
            InteractSnapshotActor {
                actor: checks::InteractionCheckActor {
                    entity_id,
                    label: label.to_owned(),
                    world_transform: specula_anim::math::Affine {
                        cols: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                        t,
                    },
                    skeleton: None,
                    landmarks: Vec::new(),
                    parent_socket: None,
                    interactions,
                    facial: None,
                },
                anim: None,
                anim_set: None,
                scale: 1.0,
                pending_model: Some((spec.clone(), None)),
            }
        };

        let gaze = specula_anim::interact::InteractionContract::Gaze {
            target_entity: 2,
            target_landmark: "head.eyes_mid".into(),
            weight: 1.0,
            head_share: 0.65,
            max_head_deg: 65.0,
            eye_vergence: true,
        };
        let job = InteractionCheckJob {
            subject_id: 1,
            subject_path: "/hero".into(),
            actors: vec![
                make_actor(1, "/hero", [0.0, 0.0, 0.0], vec![gaze]),
                make_actor(2, "/target", [0.0, 0.0, 2.0], Vec::new()),
            ],
            library: Some(Arc::clone(&shared_lib)),
            sample_hz: 15.0,
            duration_s: 0.2,
            t0: 0.0,
            max_checks: 40,
        };
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let out = job.run_until_with(cancel, || false);
        assert!(!out.is_error, "cold interaction check failed: {out:?}");
        let text = out.content.iter().find_map(|c| match c {
            Content::Text(t) => Some(t.as_str()),
            Content::Image { .. } => None,
        }).expect("text output");
        let json = Json::parse(text).unwrap();
        assert_eq!(json.get("passed").and_then(Json::as_bool), Some(true), "cold gaze check must pass: {json}");
        assert!(!text.contains("missing_target"), "must never emit missing_target on cold cache: {json}");
        let checks = json.get("checks").and_then(Json::as_array).expect("checks array");
        assert!(!checks.is_empty(), "expected gaze checks to run: {json}");
        for c in checks {
            if c.get("check").and_then(Json::as_str) == Some("gaze_angle_deg") {
                let deg = c.get("value").and_then(Json::as_f64).unwrap_or(180.0);
                assert!(deg < 10.0, "cold gaze target must resolve accurately, got {deg} deg: {json}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
