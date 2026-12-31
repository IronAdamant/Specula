//! Deferred `jobs::Reply` ticket registry and engine-thread offload wiring for `model_fit`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use specula_core::Json;
use specula_model::Style;
use specula_protocol::{SessionInfo, ToolOutput};

use crate::capture::Answer;
use crate::workers::{JobKind, Offload};
use crate::{world_error, Engine};

use super::{
    rn, run_model_fit_inner, FitJobHandle, ModelFitInput, ModelFitSpec, FIT_KEPT_FOR, FIT_WAIT_S,
    MAX_KEPT_FITS_PER_OWNER, MAX_LISTED_FIT_JOBS, MAX_RUNNING_FITS_PER_OWNER,
};

/// Registry of active and recently finished `model_fit` jobs answered through [`crate::jobs::Reply`].
#[derive(Default)]
pub(crate) struct RunningFits { next: AtomicU64, by: Mutex<BTreeMap<u64, FitEntry>> }

struct FitEntry {
    owner_key: String, session_id: String, named: bool, owner_name: Arc<OnceLock<String>>,
    max_evals: usize, evals_done: Arc<AtomicUsize>, cancel: Arc<AtomicBool>,
    started: Instant, answer: Option<mpsc::Receiver<ToolOutput>>, result: Option<(ToolOutput, Instant)>,
}
impl FitEntry {
    fn running(&self) -> bool { self.result.is_none() }
    fn display_owner(&self) -> String { self.owner_name.get().cloned().unwrap_or_else(|| self.session_id.clone()) }
}

fn fit_err(code: &str, msg: impl Into<String>) -> ToolOutput {
    ToolOutput::error(Json::obj([("error", Json::from(code)), ("message", Json::from(msg.into()))]).to_string())
}
fn fit_dropped() -> ToolOutput { fit_err("reply_dropped", "the engine dropped the model_fit job without answering (shutting down)") }

impl RunningFits {
    fn locked(&self) -> std::sync::MutexGuard<'_, BTreeMap<u64, FitEntry>> { self.by.lock().unwrap_or_else(std::sync::PoisonError::into_inner) }

    fn tidy(by: &mut BTreeMap<u64, FitEntry>) {
        for e in by.values_mut().filter(|e| e.running()) {
            let got = match e.answer.as_ref().map(mpsc::Receiver::try_recv) {
                Some(Ok(out)) => Some(out),
                Some(Err(mpsc::TryRecvError::Disconnected)) => Some(fit_dropped()),
                _ => None,
            };
            if let Some(out) = got { e.answer = None; e.result = Some((out, Instant::now())); }
        }
        let now = Instant::now();
        by.retain(|_, e| e.result.as_ref().is_none_or(|(_, at)| now.duration_since(*at) < FIT_KEPT_FOR));
        let mut kept: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
        for (id, e) in by.iter().filter(|(_, e)| !e.running()) { kept.entry(e.owner_key.as_str()).or_default().push(*id); }
        let gone: Vec<u64> = kept.values().flat_map(|ids| ids.iter().rev().skip(MAX_KEPT_FITS_PER_OWNER).copied()).collect();
        for id in gone { by.remove(&id); }
    }

    pub(crate) fn start(&self, owner_key: &str, session_id: &str, named: bool, max_evals: usize) -> Result<FitJobHandle, ToolOutput> {
        let mut by = self.locked();
        Self::tidy(&mut by);
        let mine = by.values().filter(|e| e.running() && e.owner_key == owner_key).count();
        if mine >= MAX_RUNNING_FITS_PER_OWNER {
            return Err(fit_err("job_busy", format!("you already run {mine} model_fit jobs (at most {MAX_RUNNING_FITS_PER_OWNER}): poll with {{\"mode\": \"model_fit\", \"opts\": {{\"job\": ID}}}} or cancel with {{\"mode\": \"model_fit\", \"opts\": {{\"cancel\": true}}}}")));
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let (cancel, evals_done, owner_name) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)), Arc::new(OnceLock::new()));
        by.insert(id, FitEntry {
            owner_key: owner_key.to_owned(), session_id: session_id.to_owned(), named, owner_name: Arc::clone(&owner_name),
            max_evals, evals_done: Arc::clone(&evals_done), cancel: Arc::clone(&cancel), started: Instant::now(), answer: None, result: None,
        });
        Ok(FitJobHandle { id, cancel, evals_done, owner_name, outlives_session: named })
    }

    pub(crate) fn end(&self, id: u64) { self.locked().remove(&id); }
    pub(crate) fn park(&self, id: u64, rx: mpsc::Receiver<ToolOutput>) { if let Some(e) = self.locked().get_mut(&id) { e.answer = Some(rx); } }

    /// Immediately cancels and removes any unnamed session's active `model_fit` jobs on disconnect.
    pub(crate) fn close_session(&self, session_id: &str) {
        self.locked().retain(|_, e| if !e.named && e.session_id == session_id { e.cancel.store(true, Ordering::Relaxed); false } else { true });
    }

    pub(crate) fn cancel(&self, owner_key: &str, job: Option<u64>, force: bool, can_force: bool) -> Result<Json, ToolOutput> {
        let mut by = self.locked();
        Self::tidy(&mut by);
        if let Some(id) = job {
            let Some(e) = by.get(&id) else { return Err(fit_err("unknown_job", format!("there is no model_fit job {id}"))) };
            let who = e.display_owner();
            if e.owner_key != owner_key && !force {
                return Err(ToolOutput::error(Json::obj([("error", Json::from("not_job_owner")), ("message", Json::from(format!("model_fit job {id} belongs to {who}; only they may cancel it"))), ("job", Json::from(id)), ("owner", Json::from(who.as_str()))]).to_string()));
            }
            if e.owner_key != owner_key && !can_force {
                let need = crate::authority::Authority::Lead.name();
                return Err(ToolOutput::error(crate::authority::refusal(crate::authority::Site::ForceOverride, format!("model_fit job {id} belongs to {who}: forced cancel requires {need} authority")).with("job", id).with("owner", who.as_str()).with("needs", need).to_json().to_string()));
            }
            if !e.running() { return Ok(Json::obj([("cancelled", Json::from(0u64)), ("job", Json::from(id)), ("status", Json::from("already_finished"))])); }
            e.cancel.store(true, Ordering::Relaxed);
            return Ok(Json::obj([("cancelled", Json::from(1u64)), ("job", Json::from(id))]));
        }
        let mut stopped = Vec::new();
        for (&id, e) in by.iter() { if e.running() && e.owner_key == owner_key { e.cancel.store(true, Ordering::Relaxed); stopped.push(id); } }
        if stopped.is_empty() && by.values().any(|e| e.running() && e.owner_key != owner_key) {
            let mut others: Vec<String> = by.values().filter(|e| e.running() && e.owner_key != owner_key).map(FitEntry::display_owner).collect();
            others.sort(); others.dedup();
            return Err(ToolOutput::error(Json::obj([("error", Json::from("not_job_owner")), ("message", Json::from(format!("you run no model_fit job; running jobs belong to {}", others.join(", ")))), ("owners", Json::arr(others.into_iter().map(Json::from)))]).to_string()));
        }
        Ok(Json::obj([("cancelled", Json::from(stopped.len())), ("jobs", Json::arr(stopped.into_iter().map(Json::from)))]))
    }

    pub(crate) fn ask(&self, owner_key: &str, id: u64, wait: Duration, any: bool) -> ToolOutput {
        let taken = {
            let mut by = self.locked();
            Self::tidy(&mut by);
            match by.get_mut(&id) {
                None => return fit_err("unknown_job", format!("there is no model_fit job {id}")),
                Some(e) if e.owner_key != owner_key && !any => {
                    let who = e.display_owner();
                    return ToolOutput::error(Json::obj([("error", Json::from("not_job_owner")), ("message", Json::from(format!("model_fit job {id} belongs to {who}; only they may read it"))), ("job", Json::from(id)), ("owner", Json::from(who.as_str()))]).to_string());
                }
                Some(e) => match &e.result {
                    Some((out, _)) => return out.clone(),
                    None if wait.is_zero() => None,
                    None => e.answer.take(),
                },
            }
        };
        let got = taken.map(|rx| (rx.recv_timeout(wait), rx));
        let mut by = self.locked();
        let Some(e) = by.get_mut(&id) else { return fit_err("unknown_job", format!("there is no model_fit job {id}")) };
        match got {
            Some((Ok(out), _)) => { e.result = Some((out.clone(), Instant::now())); return out; }
            Some((Err(mpsc::RecvTimeoutError::Disconnected), _)) => { let d = fit_dropped(); e.result = Some((d.clone(), Instant::now())); return d; }
            Some((Err(mpsc::RecvTimeoutError::Timeout), rx)) => e.answer = Some(rx),
            None => {}
        }
        ToolOutput::text(Self::running_json(id, e).to_string())
    }

    pub(crate) fn list(&self, owner_key: &str, all: bool) -> Json {
        let mut by = self.locked();
        Self::tidy(&mut by);
        let seen: Vec<(&u64, &FitEntry)> = by.iter().rev().filter(|(_, e)| all || e.owner_key == owner_key).collect();
        let jobs: Vec<Json> = seen.iter().take(MAX_LISTED_FIT_JOBS).map(|(&id, e)| {
            let mut j = Self::running_json(id, e);
            if let Some((out, _)) = &e.result { j.set("status", Json::from(if out.is_error { "ended_with_error" } else { "done" })); }
            j.set("owner", Json::from(e.display_owner().as_str()));
            j
        }).collect();
        Json::obj([("jobs", Json::Arr(jobs)), ("count", Json::from(seen.len()))])
    }

    fn running_json(id: u64, e: &FitEntry) -> Json {
        let next = format!("sight_measure {{\"mode\": \"model_fit\", \"opts\": {{\"job\": {id}, \"wait_s\": {FIT_WAIT_S}}}}} waits for its answer; sight_measure {{\"mode\": \"model_fit\", \"opts\": {{\"cancel\": true, \"job\": {id}}}}} stops it");
        Json::obj([("job", Json::from(id)), ("status", Json::from(if e.cancel.load(Ordering::Relaxed) { "cancelling" } else { "running" })), ("evals_done", Json::from(e.evals_done.load(Ordering::Relaxed))), ("max_evals", Json::from(e.max_evals)), ("elapsed_s", Json::from(rn(e.started.elapsed().as_secs_f64(), 10.0))), ("next", Json::from(next))])
    }
}

impl Engine {
    /// Engine-thread handler for `sight_measure mode="model_fit"` (zero disk I/O on engine thread).
    pub(crate) fn handle_sight_model_fit(&mut self, mut spec: ModelFitSpec, session: &SessionInfo, to: Answer) {
        let resolved = self.resolve_sight_output(spec.output, session);
        let owner = self.capture_owner(session);
        if let Some(h) = &spec.job_handle { let _ = h.owner_name.set(owner.name.clone()); }
        let eid = match self.world.resolve(&spec.target_a) { Ok(id) => id, Err(e) => { let _ = to.reply.send(world_error(&e)); return; } };
        let Some(rm) = self.world.get(eid).and_then(|e| e.resolved_model()) else { let _ = to.reply.send(ToolOutput::error("model_fit requires a built procedural recipe entity")); return; };
        let (mspec, built, texts) = {
            let lib = self.library.lock();
            let (Some(ms), Some(b)) = (lib.handle_spec(rm.handle).cloned(), lib.built(rm.handle).cloned()) else { let _ = to.reply.send(ToolOutput::error("model not built yet")); return; };
            let Some(t) = lib.cached_texts(&ms, b.content) else { let _ = to.reply.send(ToolOutput::error("model_fit requires a procedural JSON recipe")); return; };
            (ms, b, t)
        };
        let mut fallback = Style::default();
        for (k, v) in &built.model.materials { fallback.materials.insert(k.clone(), v.clone()); }
        let handle = spec.job_handle.take();
        let (reply, refused) = (to.reply.clone(), to.reply.clone());
        let mut job = Offload::agent(JobKind::CaptureEncode, owner, &session.id, to.call).class(crate::schedule::Class::Render);
        if handle.as_ref().is_some_and(|h| h.outlives_session) { job = job.outlives_session(); }
        let work = move |w_cancel: &crate::workers::Cancel| {
            let cancel_arc = handle.as_ref().map_or_else(|| w_cancel.flag(), |h| Arc::clone(&h.cancel));
            let _guard = specula_model::work::cancel_on(Arc::clone(&cancel_arc));
            let w_flag = w_cancel.flag();
            let progress = handle.as_ref().map(|h| h.evals_done.as_ref());
            let style = crate::project::read_text(&texts.style_path).ok().and_then(|(s, _)| Style::parse(&s).ok()).unwrap_or(fallback);
            let inp = ModelFitInput { recipe_json: &texts.recipe, style: &style, library: Some(&texts.library), base_values: &mspec.params, seed: mspec.seed, params: spec.params, scorecard: spec.scorecard, max_evals: spec.max_evals, max_work_units: spec.max_work_units, lambda_reg: spec.lambda_reg, cache: None };
            let out = match run_model_fit_inner(&inp, Some(cancel_arc.as_ref()), Some(w_flag.as_ref()), progress) {
                Ok(r) => ToolOutput::text(r.to_json(resolved.mode).to_string()),
                Err(e) if cancel_arc.load(Ordering::Relaxed) || w_cancel.is_set() => fit_err("cancelled", e),
                Err(e) => ToolOutput::error(e),
            };
            let _ = reply.send(out);
        };
        if let Err(e) = self.offload(job, work, move |_, r| { if let Err(f) = r { let _ = to.reply.send(f.to_output(JobKind::CaptureEncode)); } }) { refused.refuse(&e); }
    }
}
