//! Hardened deterministic bounded `model_fit` solver (`S3b` + `DISC-F6`, `<= 500` code LOC).
//!
//! Wires `specula_model::homo::opt_sweep::ParametricSweep` + zero-GPU `SightScorecard` +
//! 6-stage `stage_cache` (`geometry_only: true`), cooperative cancellation (`work::cancelled()` +
//! explicit `AtomicBool` token), and `jobs::Reply`-backed deferred job tickets (`wait_s <= 20 s`).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use specula_asset_ir::AssetIR;
use specula_core::{dmath, Json};
use specula_model::homo::opt_sweep::{ConstraintGate, EvalOutcome, ParamSpec, ParametricSweep, SensitivityRow};
use specula_model::{build_recipe_with_cache, build_with_cache, shared_stage_cache, BuildParams, Recipe, StageCache, Style, MAX_BUILD_WORK};
use specula_sight::{validate_two_sided, CustomGateSpec, ExpectedContactRule, ForbiddenPenRule, ScorecardProfile, ScorecardResult, SightScorecard, SpecSheetV1};

use crate::sight_compact::{parse_output_opts, SightOutputOpts, SightResponseMode};
use crate::tools::{bool_arg, check_keys, int_arg, key_value, num_in, string_arg};
use crate::world::EntityKey;

mod jobs;
pub(crate) use jobs::RunningFits;

pub const MAX_FIT_PARAMS: usize = 4;
pub const DEFAULT_MAX_EVALS: usize = 48;
pub const HARD_CAP_MAX_EVALS: usize = 80;
pub const DEFAULT_MAX_WORK_UNITS: u64 = 48 * 50_000_000;
pub const MAX_WORK_UNITS_CAP: u64 = (HARD_CAP_MAX_EVALS as u64) * MAX_BUILD_WORK;
pub const DEFAULT_LAMBDA_REG: f64 = 1.0;
pub const COMPACT_FIT_MAX_BYTES: usize = 1499;
/// Default and max synchronous wait before returning a `jobs::Reply`-backed deferred job ticket
/// (comfortably inside MCP 25 s / 30 s cutoffs so cold multi-part fits never hit `engine too busy`).
pub const FIT_WAIT_S: u64 = 20;
pub const MAX_RUNNING_FITS_PER_OWNER: usize = 2;
pub const FIT_KEPT_FOR: Duration = Duration::from_secs(30 * 60);
pub const MAX_KEPT_FITS_PER_OWNER: usize = 8;
pub const MAX_LISTED_FIT_JOBS: usize = 32;
const OUTPUT_KEYS: &[&str] = &["response_mode", "include_image"];

/// One continuous smooth recipe knob (`params` variable or JSON path like `parts[1].ops[0].by[1]`).
#[derive(Clone, Debug, PartialEq)]
pub struct FitKnobSpec { pub name: String, pub min: f64, pub max: f64, pub initial: f64, pub step: f64 }
impl FitKnobSpec {
    pub fn new(name: impl Into<String>, min: f64, max: f64, initial: f64, step: f64) -> Self { Self { name: name.into(), min, max, initial, step } }
}

/// Pure in-memory inputs for deterministic [`run_model_fit`].
pub struct ModelFitInput<'a> {
    pub recipe_json: &'a str, pub style: &'a Style, pub library: Option<&'a BTreeMap<String, String>>,
    pub base_values: &'a [(String, f64)], pub seed: Option<u64>, pub params: Vec<FitKnobSpec>,
    pub scorecard: SightScorecard, pub max_evals: usize, pub max_work_units: u64, pub lambda_reg: f64,
    pub cache: Option<&'a StageCache>,
}

/// Deterministic optimization result returned by [`run_model_fit`].
#[derive(Clone, Debug, PartialEq)]
pub struct ModelFitResult {
    pub feasible: bool, pub evals_used: usize, pub work_units_used: u64,
    pub best_params: BTreeMap<String, f64>, pub initial_params: BTreeMap<String, f64>,
    pub before: ScorecardResult, pub after: ScorecardResult, pub sensitivity: Vec<SensitivityRow>,
}

impl ModelFitResult {
    /// Formats compact `< 1.5 KB` JSON with all 7 contract fields.
    pub fn to_compact_json(&self) -> Json {
        let best: Vec<(&str, Json)> = self.best_params.iter().map(|(k, &v)| (k.as_str(), Json::from(rn(v, 1e4)))).collect();
        let patch: Vec<Json> = self.best_params.iter().map(|(k, &to)| {
            let from = self.initial_params.get(k).copied().unwrap_or(to);
            Json::obj([("path", Json::from(k.as_str())), ("from", Json::from(rn(from, 1e4))), ("to", Json::from(rn(to, 1e4)))])
        }).collect();
        let mut g_rows: Vec<(f64, Json)> = self.before.gates.iter().map(|bg| {
            let av = self.after.gates.iter().find(|ag| ag.name == bg.name).map_or(bg.value, |ag| ag.value);
            (bg.margin, Json::obj([("n", Json::from(bg.name.as_str())), ("b", Json::from(rn(bg.value, 1e3))), ("a", Json::from(rn(av, 1e3))), ("lim", Json::from(rn(bg.limit, 1e3)))]))
        }).collect();
        g_rows.sort_by(|a, b| a.0.total_cmp(&b.0)); g_rows.truncate(6);
        let sens: Vec<Json> = self.sensitivity.iter().map(|row| {
            let mut sl: Vec<(&str, f64)> = row.metric_deltas.keys().filter_map(|m| row.slope(m).filter(|s| s.is_finite() && s.abs() > 1e-6).map(|s| (m.as_str(), s))).collect();
            sl.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()).then_with(|| a.0.cmp(b.0))); sl.truncate(3);
            let so: Vec<(&str, Json)> = sl.into_iter().map(|(m, s)| (m, Json::from(rn(s, 1e2)))).collect();
            Json::obj([("p", Json::from(row.param.as_ref())), ("d", Json::from(rn(row.delta, 1e4))), ("slopes", Json::obj(so))])
        }).collect();
        let spots: Vec<Json> = self.after.hotspots.iter().take(3).map(|h| h.to_json()).collect();
        let mut out = Json::obj([
            ("feasible", Json::Bool(self.feasible)), ("evals_used", Json::from(self.evals_used)),
            ("best_params", Json::obj(best)), ("ready_to_apply_patch", Json::Arr(patch)),
            ("before_vs_after", Json::obj([
                ("before", Json::obj([("passed", Json::Bool(self.before.passed)), ("worst_margin", Json::from(rn(self.before.worst_margin, 1e4)))])),
                ("after", Json::obj([("passed", Json::Bool(self.after.passed)), ("worst_margin", Json::from(rn(self.after.worst_margin, 1e4)))])),
                ("gates", Json::Arr(g_rows.into_iter().map(|(_, j)| j).collect())),
            ])),
            ("sensitivity_table", Json::Arr(sens)), ("hotspots", Json::Arr(spots)),
        ]);
        trim_fit_json(&mut out, COMPACT_FIT_MAX_BYTES);
        out
    }

    pub fn to_json(&self, mode: SightResponseMode) -> Json {
        if mode != SightResponseMode::Triage { return self.to_compact_json(); }
        let best: Vec<(&str, Json)> = self.best_params.iter().map(|(k, &v)| (k.as_str(), Json::from(rn(v, 1e4)))).collect();
        let mut out = Json::obj([("feasible", Json::Bool(self.feasible)), ("evals_used", Json::from(self.evals_used)), ("best_params", Json::obj(best)), ("worst_margin", Json::from(rn(self.after.worst_margin, 1e4)))]);
        if let Some(h) = self.after.hotspots.first() { out.set("hotspot", h.to_json()); }
        out
    }
}

/// Caller-thread / engine-thread action for `sight_measure mode="model_fit"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FitCallAction { Run { wait_s: u64 }, Poll { job: u64, wait_s: u64 }, Cancel { job: Option<u64>, force: bool }, List }

/// Shared handle linking a tracked [`RunningFits`] entry to its worker thread.
#[derive(Clone, Debug)]
pub(crate) struct FitJobHandle {
    pub id: u64, pub cancel: Arc<AtomicBool>, pub evals_done: Arc<AtomicUsize>,
    pub owner_name: Arc<OnceLock<String>>, pub outlives_session: bool,
}

/// Parsed bounded request for `sight_measure mode="model_fit"`.
#[derive(Clone, Debug)]
pub struct ModelFitSpec {
    pub target_a: EntityKey, pub params: Vec<FitKnobSpec>, pub scorecard: SightScorecard,
    pub max_evals: usize, pub max_work_units: u64, pub lambda_reg: f64, pub output: SightOutputOpts,
    pub(crate) action: FitCallAction, pub(crate) job_handle: Option<FitJobHandle>,
}

/// Executes bounded deterministic `model_fit` using `ParametricSweep`, `SightScorecard`, and
/// `stage_cache` (`geometry_only: true`, zero wall-clock timers), honoring `work::cancelled()`.
pub fn run_model_fit(input: &ModelFitInput<'_>) -> Result<ModelFitResult, String> { run_model_fit_inner(input, None, None, None) }

/// Executes [`run_model_fit`] with an explicit cooperative `cancel` token checked alongside
/// [`specula_model::work::cancelled()`] before every candidate build.
pub fn run_model_fit_cancellable(input: &ModelFitInput<'_>, cancel: Option<&AtomicBool>) -> Result<ModelFitResult, String> {
    run_model_fit_inner(input, cancel, None, None)
}

fn run_model_fit_inner(input: &ModelFitInput<'_>, cancel: Option<&AtomicBool>, extra_cancel: Option<&AtomicBool>, progress: Option<&AtomicUsize>) -> Result<ModelFitResult, String> {
    validate_fit_input(input)?;
    let is_cancelled = || specula_model::work::cancelled() || cancel.is_some_and(|c| c.load(Ordering::Relaxed)) || extra_cancel.is_some_and(|c| c.load(Ordering::Relaxed));
    if is_cancelled() { return Err(specula_model::work::CANCELLED.to_owned()); }
    let base_json = Json::parse(input.recipe_json).map_err(|e| format!("invalid recipe JSON: {e}"))?;
    let declared: BTreeSet<String> = base_json.get("params").and_then(Json::as_object).map(|ps| ps.iter().map(|(k, _)| k.clone()).collect()).unwrap_or_default();
    let fast_vars = input.params.iter().all(|k| !is_json_path(&k.name) && declared.contains(&k.name));
    let parsed_rec = if fast_vars {
        Some(Recipe::parse(input.recipe_json, input.style).map_err(|e| format!("recipe parse failed: {e}"))?)
    } else {
        for k in &input.params {
            if is_json_path(&k.name) { set_json_number_path(&mut base_json.clone(), &k.name, k.initial)?; }
            else if !declared.contains(&k.name) { return Err(format!("knob '{}' is neither a declared recipe param nor a valid JSON path", k.name)); }
        }
        None
    };

    let cache: &StageCache = match input.cache { Some(c) => c, None => shared_stage_cache() };
    let eval_cand = |x: &[f64]| -> Result<(ScorecardResult, u64), String> {
        if is_cancelled() { return Err(specula_model::work::CANCELLED.to_owned()); }
        let mut vals: Vec<(String, f64)> = input.base_values.to_vec();
        let mut patched = (!fast_vars).then(|| base_json.clone());
        for (k, &v) in input.params.iter().zip(x) {
            if is_json_path(&k.name) { set_json_number_path(patched.as_mut().expect("cloned"), &k.name, v)?; }
            else if let Some(slot) = vals.iter_mut().find(|(n, _)| n == &k.name) { slot.1 = v; } else { vals.push((k.name.clone(), v)); }
        }
        let vrefs: Vec<(&str, f64)> = vals.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        let bp = BuildParams { style: input.style, values: &vrefs, seed: input.seed, library: input.library, specimens: None, adapter_is_discrete: false, geometry_only: true };
        let model = match (&parsed_rec, patched) {
            (Some(rec), None) => build_recipe_with_cache(rec, &bp, cache),
            (_, Some(doc)) => build_with_cache(&doc.to_string(), &bp, cache),
            _ => unreachable!(),
        }.map_err(|e| format!("recipe build failed: {e}"))?;
        if let Some(p) = progress { p.fetch_add(1, Ordering::Relaxed); }
        let ir = AssetIR::from_specula_model(&model, None).map_err(|e| format!("AssetIR failed: {e}"))?;
        Ok((input.scorecard.evaluate(&ir, &ir.geometry.positions), model.extras.work.max(1)))
    };

    let p0: Vec<f64> = input.params.iter().map(|k| k.initial).collect();
    let (before, mut work_used) = eval_cand(&p0)?;
    validate_two_sided(&before.gates)?;

    let to_out = |res: &ScorecardResult, x: &[f64]| EvalOutcome {
        gates: res.gates.iter().map(|g| g.to_constraint_gate()).collect::<Vec<ConstraintGate>>(),
        secondary_cost: l2_reg(x, &input.params, input.lambda_reg),
    };
    let mut memo: BTreeMap<Vec<u64>, (EvalOutcome, ScorecardResult)> = BTreeMap::new();
    memo.insert(bits_key(&p0), (to_out(&before, &p0), before.clone()));
    let specs: Vec<ParamSpec> = input.params.iter().map(|k| ParamSpec::new(Cow::Owned(k.name.clone()), k.min, k.max, k.initial, k.step)).collect();
    let mut cancelled_abort = false;

    let sweep = ParametricSweep::new(specs).with_max_evals(input.max_evals).run(|x| {
        if cancelled_abort || is_cancelled() { cancelled_abort = true; return EvalOutcome { gates: Vec::new(), secondary_cost: f64::INFINITY }; }
        let key = bits_key(x);
        if let Some((out, _)) = memo.get(&key) { return out.clone(); }
        if work_used >= input.max_work_units { return EvalOutcome { gates: Vec::new(), secondary_cost: f64::INFINITY }; }
        match eval_cand(x) {
            Ok((res, w)) => {
                work_used = work_used.saturating_add(w);
                if validate_two_sided(&res.gates).is_err() { return EvalOutcome { gates: Vec::new(), secondary_cost: f64::INFINITY }; }
                let out = to_out(&res, x);
                memo.insert(key, (out.clone(), res));
                out
            }
            Err(_) => {
                if is_cancelled() { cancelled_abort = true; }
                EvalOutcome { gates: Vec::new(), secondary_cost: f64::INFINITY }
            }
        }
    });

    if cancelled_abort || is_cancelled() { return Err(specula_model::work::CANCELLED.to_owned()); }
    let after = memo.get(&bits_key(&sweep.best_params)).map(|(_, r)| r.clone()).unwrap_or_else(|| before.clone());
    let (mut best_params, mut initial_params) = (BTreeMap::new(), BTreeMap::new());
    for (k, &v) in input.params.iter().zip(&sweep.best_params) { best_params.insert(k.name.clone(), v); initial_params.insert(k.name.clone(), k.initial); }
    Ok(ModelFitResult {
        feasible: sweep.best_outcome.feasible() && after.passed, evals_used: sweep.evaluations, work_units_used: work_used,
        best_params, initial_params, before, after, sensitivity: sweep.sensitivity,
    })
}

fn validate_fit_input(input: &ModelFitInput<'_>) -> Result<(), String> {
    if input.params.is_empty() || input.params.len() > MAX_FIT_PARAMS {
        return Err(format!("model_fit requires 1..={MAX_FIT_PARAMS} continuous knobs per solve (got {})", input.params.len()));
    }
    if input.max_evals == 0 || input.max_evals > HARD_CAP_MAX_EVALS { return Err(format!("'max_evals' must be in 1..={HARD_CAP_MAX_EVALS} (got {})", input.max_evals)); }
    if input.max_work_units == 0 || input.max_work_units > MAX_WORK_UNITS_CAP { return Err(format!("'max_work_units' must be in 1..={MAX_WORK_UNITS_CAP}")); }
    if !input.lambda_reg.is_finite() || input.lambda_reg <= 0.0 { return Err("'lambda_reg' must be finite and > 0.0 (mandatory L2 regularization)".into()); }
    let mut seen = BTreeSet::new();
    for k in &input.params {
        if k.name.trim().is_empty() || !seen.insert(k.name.as_str()) { return Err(format!("invalid or duplicate knob name '{}'", k.name)); }
        if ![k.min, k.max, k.initial, k.step].iter().all(|v| v.is_finite()) || k.min >= k.max || k.step <= 0.0 { return Err(format!("knob '{}' has invalid bounds/step", k.name)); }
        if k.initial < k.min || k.initial > k.max { return Err(format!("knob '{}' initial {} outside [{}, {}]", k.name, k.initial, k.min, k.max)); }
    }
    Ok(())
}

fn l2_reg(x: &[f64], specs: &[FitKnobSpec], lambda_reg: f64) -> f64 {
    lambda_reg * x.iter().zip(specs).map(|(&p, s)| { let d = (p - s.initial) / (s.max - s.min).max(1e-9); d * d }).sum::<f64>()
}
fn bits_key(x: &[f64]) -> Vec<u64> { x.iter().map(|&v| (v + 0.0).to_bits()).collect() }
fn is_json_path(name: &str) -> bool { name.starts_with('/') || name.contains('.') || name.contains('[') }

fn parse_path_segments(path: &str) -> Result<Vec<String>, String> {
    let segs: Vec<String> = if let Some(rest) = path.strip_prefix('/') { rest.split('/').map(str::to_owned).collect() } else {
        let mut out = Vec::new();
        for tok in path.split('.') {
            let mut rem = tok;
            while let Some(bi) = rem.find('[') {
                if bi > 0 { out.push(rem[..bi].to_owned()); }
                let rest = &rem[bi + 1..];
                let ei = rest.find(']').ok_or_else(|| format!("unclosed '[' in knob path '{path}'"))?;
                out.push(rest[..ei].to_owned()); rem = &rest[ei + 1..];
            }
            if !rem.is_empty() { out.push(rem.to_owned()); }
        }
        out
    };
    if segs.is_empty() { Err(format!("empty knob path '{path}'")) } else { Ok(segs) }
}

pub(crate) fn set_json_number_path(root: &mut Json, path: &str, value: f64) -> Result<(), String> {
    let segs = parse_path_segments(path)?;
    {
        let mut cur = &mut *root;
        for seg in &segs {
            cur = match cur {
                Json::Obj(ps) => ps.iter_mut().find(|(k, _)| k == seg).map(|(_, v)| v).ok_or_else(|| format!("knob path '{path}': missing '{seg}'"))?,
                Json::Arr(a) => { let i = seg.parse::<usize>().map_err(|_| format!("knob path '{path}': bad index '{seg}'"))?; a.get_mut(i).ok_or_else(|| format!("knob path '{path}': index {i} OOB"))? }
                _ => return Err(format!("knob path '{path}': non-container at '{seg}'")),
            };
        }
        if !matches!(cur, Json::Num(_)) { return Err(format!("knob path '{path}' must address a numeric leaf")); }
        *cur = Json::Num(value);
    }
    mirror_homo_rig_patch(root, &segs, value);
    Ok(())
}

/// Mirrors literal `stature`/`build`/`age` JSON path patches between `parts[i].shape.<field>`
/// (`op` in `homo_body`/`homo`/`homo_head`) and `rig.homo.<field>` when both carry literal numbers,
/// preventing skeleton-vs-mesh desync (`check_homo_rig_consistency`) during `model_fit` sweeps.
fn mirror_homo_rig_patch(root: &mut Json, segs: &[String], value: f64) {
    let is_homo_op = |s: &Json| matches!(s.get("op").and_then(Json::as_str), Some("homo_body" | "homo" | "homo_head"));
    if segs.len() == 4 && segs[0] == "parts" && segs[2] == "shape" && matches!(segs[3].as_str(), "stature" | "build" | "age") {
        let field = &segs[3];
        let is_homo_part = segs[1].parse::<usize>().ok()
            .and_then(|i| root.get("parts")?.as_array()?.get(i)?.get("shape"))
            .is_some_and(is_homo_op);
        if is_homo_part {
            if let Json::Obj(root_ps) = root {
                if let Some((_, Json::Obj(rig_ps))) = root_ps.iter_mut().find(|(k, _)| k == "rig") {
                    if let Some((_, Json::Obj(homo_ps))) = rig_ps.iter_mut().find(|(k, _)| k == "homo") {
                        if let Some((_, slot @ Json::Num(_))) = homo_ps.iter_mut().find(|(k, _)| k == field) {
                            *slot = Json::Num(value);
                        }
                    }
                }
            }
        }
    } else if segs.len() == 3 && segs[0] == "rig" && segs[1] == "homo" && matches!(segs[2].as_str(), "stature" | "build" | "age") {
        let field = &segs[2];
        if let Json::Obj(root_ps) = root {
            if let Some((_, Json::Arr(parts))) = root_ps.iter_mut().find(|(k, _)| k == "parts") {
                for p in parts {
                    if p.get("shape").is_some_and(is_homo_op) {
                        if let Json::Obj(pps) = p {
                            if let Some((_, Json::Obj(sps))) = pps.iter_mut().find(|(k, _)| k == "shape") {
                                if let Some((_, slot @ Json::Num(_))) = sps.iter_mut().find(|(k, _)| k == field) {
                                    *slot = Json::Num(value);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Parses and bounds `sight_measure mode="model_fit"` (called after `merge_opts`).
pub(crate) fn parse_model_fit(args: &Json) -> Result<ModelFitSpec, String> {
    check_keys(args, "sight_measure model_fit", &[OUTPUT_KEYS, &[
        "mode", "target_a", "profile", "params", "max_evals", "max_work_units", "lambda_reg",
        "muscle", "foot_side", "ground_y", "expected_contacts", "forbidden_penetrations", "sheet", "custom_gates", "lod", "time_s",
        "wait_s", "job", "cancel", "force", "list",
    ]])?;
    let output = parse_output_opts(args)?;
    let opt_ta = args.get("target_a").filter(|v| !v.is_null()).map(|v| key_value(v, "target_a")).transpose()?;
    let (job, cancel, force, list) = (int_arg(args, "job", 1, u64::MAX >> 11)?, bool_arg(args, "cancel")?, bool_arg(args, "force")?, bool_arg(args, "list")?);
    let (wait_s, has_params) = (int_arg(args, "wait_s", 0, FIT_WAIT_S)?, args.get("params").is_some_and(|v| !v.is_null()));
    let ctrl_spec = |action: FitCallAction| ModelFitSpec {
        target_a: opt_ta.clone().unwrap_or(EntityKey::Id(0)), params: Vec::new(), scorecard: SightScorecard::for_profile(ScorecardProfile::HardSurfaceFast),
        max_evals: DEFAULT_MAX_EVALS, max_work_units: DEFAULT_MAX_WORK_UNITS, lambda_reg: DEFAULT_LAMBDA_REG, output, action, job_handle: None,
    };
    if list == Some(true) {
        if has_params || job.is_some() || cancel == Some(true) || force.is_some() { return Err("model_fit 'list' stands alone (cannot combine with 'params', 'job', 'cancel', or 'force')".into()); }
        return Ok(ctrl_spec(FitCallAction::List));
    }
    if cancel == Some(true) {
        if has_params { return Err("model_fit 'cancel' cannot be combined with 'params'".into()); }
        if force == Some(true) && job.is_none() { return Err("model_fit 'force' cancels one specific fit: pass both 'cancel': true and 'job': N".into()); }
        return Ok(ctrl_spec(FitCallAction::Cancel { job, force: force == Some(true) }));
    }
    if force.is_some() { return Err("model_fit 'force' requires 'cancel': true and 'job': N".into()); }
    if let Some(id) = job {
        if has_params { return Err("model_fit 'job' polls a deferred fit and cannot be combined with 'params'".into()); }
        return Ok(ctrl_spec(FitCallAction::Poll { job: id, wait_s: wait_s.unwrap_or(0) }));
    }
    let target_a = opt_ta.ok_or("'target_a' is required for model_fit")?;
    let profile = string_arg(args, "profile")?.map_or(Ok(ScorecardProfile::HardSurfaceFast), |s| ScorecardProfile::parse(s).ok_or_else(|| format!("unknown scorecard profile '{}'", crate::bounds::echo(s))))?;
    let parr = args.get("params").and_then(Json::as_array).ok_or("'params' array (1..=4 knobs) is required")?;
    if parr.is_empty() || parr.len() > MAX_FIT_PARAMS { return Err(format!("model_fit requires 1..={MAX_FIT_PARAMS} knobs (got {})", parr.len())); }
    let mut params = Vec::with_capacity(parr.len());
    for item in parr {
        let name = item.get("name").and_then(Json::as_str).filter(|s| !s.trim().is_empty()).ok_or("param missing 'name'")?.to_owned();
        let (min, max) = (item.get("min").and_then(Json::as_f64).ok_or("param missing 'min'")?, item.get("max").and_then(Json::as_f64).ok_or("param missing 'max'")?);
        if !min.is_finite() || !max.is_finite() || min >= max { return Err(format!("param '{name}' requires finite min < max")); }
        let (initial, step) = (item.get("initial").and_then(Json::as_f64).unwrap_or(0.5 * (min + max)), item.get("step").and_then(Json::as_f64).unwrap_or(0.20 * (max - min)));
        if !initial.is_finite() || initial < min || initial > max || !step.is_finite() || step <= 0.0 { return Err(format!("param '{name}' invalid initial/step")); }
        params.push(FitKnobSpec { name, min, max, initial, step });
    }
    let sc = parse_fit_scorecard(args, profile)?;
    let max_evals = int_arg(args, "max_evals", 1, HARD_CAP_MAX_EVALS as u64)?.unwrap_or(DEFAULT_MAX_EVALS as u64) as usize;
    let max_work_units = int_arg(args, "max_work_units", 1, MAX_WORK_UNITS_CAP)?.unwrap_or(DEFAULT_MAX_WORK_UNITS);
    let lambda_reg = f64::from(num_in(args, "lambda_reg", 0.01..=100.0)?.unwrap_or(DEFAULT_LAMBDA_REG as f32));
    Ok(ModelFitSpec { target_a, params, scorecard: sc, max_evals, max_work_units, lambda_reg, output, action: FitCallAction::Run { wait_s: wait_s.unwrap_or(FIT_WAIT_S) }, job_handle: None })
}

fn parse_fit_scorecard(args: &Json, profile: ScorecardProfile) -> Result<SightScorecard, String> {
    let mut sc = SightScorecard::for_profile(profile);
    if let Some(m) = num_in(args, "muscle", 0.0..=1.5)? { sc.muscle = m; }
    if let Some(s) = string_arg(args, "foot_side")? { sc.foot_side = s.to_owned(); }
    if let Some(gy) = num_in(args, "ground_y", -1.0e5..=1.0e5)? { sc.ground_y = Some(gy); }
    if let Some(sv) = args.get("sheet").filter(|v| !v.is_null()) { sc.spec_sheet = Some(SpecSheetV1::from_json(sv)?); }
    if let Some(ec) = args.get("expected_contacts").and_then(Json::as_array) {
        for r in ec.iter().take(16) {
            sc.expected_contacts.push(ExpectedContactRule {
                part_a: r.get("part_a").and_then(Json::as_str).ok_or("expected_contact missing part_a")?.into(),
                part_b: r.get("part_b").and_then(Json::as_str).ok_or("expected_contact missing part_b")?.into(),
                min_contact_pct: r.get("min_contact_pct").and_then(Json::as_f64).unwrap_or(1.0) as f32,
                max_gap_mm: r.get("max_gap_mm").and_then(Json::as_f64).unwrap_or(2.0) as f32,
                max_pen_mm: r.get("max_pen_mm").and_then(Json::as_f64).unwrap_or(1.0) as f32,
                max_support_tilt_deg: r.get("max_support_tilt_deg").and_then(Json::as_f64).map(|v| v as f32),
            });
        }
    }
    if let Some(fp) = args.get("forbidden_penetrations").and_then(Json::as_array) {
        for r in fp.iter().take(16) {
            sc.forbidden_penetrations.push(ForbiddenPenRule {
                part_a: r.get("part_a").and_then(Json::as_str).ok_or("forbidden_pen missing part_a")?.into(),
                part_b: r.get("part_b").and_then(Json::as_str).ok_or("forbidden_pen missing part_b")?.into(),
                max_pen_mm: r.get("max_pen_mm").and_then(Json::as_f64).unwrap_or(0.5) as f32,
                min_clearance_mm: r.get("min_clearance_mm").and_then(Json::as_f64).unwrap_or(0.0) as f32,
            });
        }
    }
    if let Some(cg) = args.get("custom_gates").and_then(Json::as_array) { for item in cg.iter().take(32) { sc.custom_gates.push(CustomGateSpec::from_json(item)?); } }
    Ok(sc)
}

fn trim_fit_json(obj: &mut Json, cap: usize) {
    for key in ["hotspots", "sensitivity_table"] {
        while obj.to_string().len() > cap {
            let pop = if let Json::Obj(ps) = obj {
                ps.iter_mut().find(|(k, _)| k == key).is_some_and(|(_, v)| if let Json::Arr(a) = v { a.pop().is_some() } else { false })
            } else { false };
            if !pop { break; }
        }
    }
    while obj.to_string().len() > cap {
        let pop = if let Json::Obj(ps) = obj {
            ps.iter_mut().find(|(k, _)| k == "before_vs_after").is_some_and(|(_, v)| {
                if let Json::Obj(bva) = v { bva.iter_mut().find(|(k, _)| k == "gates").is_some_and(|(_, gv)| if let Json::Arr(a) = gv { a.pop().is_some() } else { false }) } else { false }
            })
        } else { false };
        if !pop { break; }
    }
}

#[inline] fn rn(v: f64, s: f64) -> f64 { if !v.is_finite() || s == 0.0 { 0.0 } else { let r = dmath::round_f64(v * s) / s; if r == 0.0 { 0.0 } else { r } } }

#[cfg(test)]
mod tests;
