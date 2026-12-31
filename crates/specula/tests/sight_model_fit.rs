#![cfg(feature = "agent")]
#![forbid(unsafe_code)]

//! Sight Next Phase S3b — `SightScorecard` & Hardened Deterministic `model_fit` Verification.
//!
//! Proves:
//! (a) bit-identical determinism of `best_params`, margins, and sensitivity across repeated runs;
//! (b) fail-closed rejection of `> 4` knobs, invalid bounds, `max_evals > 80`, `lambda_reg <= 0`,
//!     and one-sided smoothness-only gate lists (anti-Goodhart);
//! (c) clean `< 10 s` CPU convergence on misaligned hard-surface & rigged-prop recipes using
//!     `stage_cache` + `geometry_only: true`, L2 artist regularization, and `< 1.5 KB` JSON output.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use specula::sight_fit_engine::{
    run_model_fit, run_model_fit_cancellable, FitKnobSpec, ModelFitInput, COMPACT_FIT_MAX_BYTES,
    DEFAULT_LAMBDA_REG, DEFAULT_MAX_EVALS, DEFAULT_MAX_WORK_UNITS,
};
use specula::sight_lab_tools::{definitions, parse, MeasureMode, SightLabCall};
use specula::Tools;
use specula_asset_ir::AssetIR;
use specula_core::Json;
use specula_model::{build_with_cache, BuildParams, StageCache, StageId, Style};
use specula_protocol::{Content, SessionInfo, ToolHandler, ToolOutput};
use specula_sight::{
    validate_two_sided, CustomGateSpec, ExpectedContactRule, FairnessMode, GatePolarity,
    ScorecardProfile, SightScorecard, SpecRule, SpecRuleKind, SpecSheetV1,
};

const FIT_STYLE: &str = r##"{"style":"fit_test","materials":{
  "steel":{"color":"#7d8c9c","roughness":0.42,"metallic":0.45,"specular":0.55},
  "bronze":{"color":"#9c7848","roughness":0.38,"metallic":0.75,"specular":0.68},
  "skin":{"color":"#b3907c","roughness":0.78,"specular":0.22},
  "hide":{"color":"#5c6b4e","roughness":0.76,"specular":0.18}
}}"##;

const PEDESTAL_RECIPE: &str = r##"{
  "recipe": 1, "name": "fit_pedestal", "lods": [], "smooth_angle": 28,
  "params": {
    "base_w": { "default": 0.44, "min": 0.30, "max": 0.80 },
    "col_y":  { "default": 0.36, "min": 0.10, "max": 0.50 },
    "col_r":  { "default": 0.14, "min": 0.08, "max": 0.28 }
  },
  "parts": [
    { "name": "base", "material": "steel",
      "shape": { "op": "box", "size": ["base_w", 0.24, "base_w"], "bevel": 0.015 } },
    { "name": "column", "material": "bronze",
      "shape": { "op": "cylinder", "radius": "col_r", "height": 0.44, "sides": 20 },
      "ops": [{ "op": "move", "by": [0.0, "col_y", 0.0] }] }
  ]
}"##;

const JSON_PATH_RECIPE: &str = r##"{
  "recipe": 1, "name": "fit_path_prop", "lods": [], "smooth_angle": 28,
  "parts": [
    { "name": "base", "material": "steel",
      "shape": { "op": "box", "size": [0.50, 0.20, 0.50], "bevel": 0.015 } },
    { "name": "cap", "material": "bronze",
      "shape": { "op": "cylinder", "radius": 0.16, "height": 0.30, "sides": 18 },
      "ops": [{ "op": "move", "by": [0.0, 0.31, 0.0] }] }
  ]
}"##;

const CREATURE_RECIPE: &str = r##"{
  "recipe": 1, "name": "fit_creature", "lods": [],
  "parts": [
    { "name": "torso", "material": "hide",
      "shape": { "op": "sphere", "radius": 0.34, "subdivisions": 3 },
      "ops": [{ "op": "scale", "by": [0.85, 0.72, 1.40] }, { "op": "move", "by": [0.0, 0.52, 0.0] }] },
    { "name": "head", "material": "hide",
      "shape": { "op": "sphere", "radius": 0.17, "subdivisions": 3 },
      "ops": [{ "op": "move", "by": [0.0, 0.68, 0.55] }] }
  ]
}"##;

fn pedestal_scorecard() -> SightScorecard {
    let sheet = SpecSheetV1 {
        name: "pedestal_spec".into(),
        rules: vec![
            SpecRule { id: "base_w".into(), label: "base width".into(), kind: SpecRuleKind::AxisSpanMm { target: "part:steel".into(), axis: 0, target_mm: 560.0, tol_mm: 25.0 } },
            SpecRule { id: "col_d".into(), label: "column dia".into(), kind: SpecRuleKind::AxisSpanMm { target: "part:bronze".into(), axis: 0, target_mm: 360.0, tol_mm: 20.0 } },
        ],
    };
    SightScorecard::for_profile(ScorecardProfile::HardSurfaceFast)
        .with_ground_y(0.0)
        .with_expected_contact(ExpectedContactRule { part_a: "bronze".into(), part_b: "steel".into(), min_contact_pct: 5.0, max_gap_mm: 2.0, max_pen_mm: 1.5, max_support_tilt_deg: None })
        .with_spec_sheet(sheet)
}

fn pedestal_knobs() -> Vec<FitKnobSpec> {
    vec![
        FitKnobSpec::new("base_w", 0.32, 0.76, 0.44, 0.08),
        FitKnobSpec::new("col_y", 0.14, 0.42, 0.36, 0.06),
        FitKnobSpec::new("col_r", 0.10, 0.24, 0.14, 0.03),
    ]
}

#[test]
fn deterministic_bit_identical_convergence_and_compact_json_under_10s() {
    let style = Style::parse(FIT_STYLE).expect("style");
    let cache_a = StageCache::with_defaults();
    let cache_b = StageCache::with_defaults();
    let run_once = |cache: &StageCache| run_model_fit(&ModelFitInput {
        recipe_json: PEDESTAL_RECIPE, style: &style, library: None, base_values: &[], seed: Some(7),
        params: pedestal_knobs(), scorecard: pedestal_scorecard(),
        max_evals: DEFAULT_MAX_EVALS, max_work_units: DEFAULT_MAX_WORK_UNITS,
        lambda_reg: DEFAULT_LAMBDA_REG, cache: Some(cache),
    });

    let t0 = Instant::now();
    let r1 = run_once(&cache_a).expect("fit run 1");
    let took_pedestal = t0.elapsed();
    let r2 = run_once(&cache_b).expect("fit run 2");

    // Quiet dev-profile measurement: ~180 ms -> 5x budget = 900 ms.
    assert!(
        took_pedestal < specula_core::speed_budget(Duration::from_millis(900)),
        "pedestal model_fit took {took_pedestal:?}"
    );
    assert!(!r1.before.passed, "initial misaligned pedestal must fail before fit");
    assert!(r1.feasible && r1.after.passed, "must converge to feasible solution: {r1:?}");
    assert!(r1.evals_used <= DEFAULT_MAX_EVALS && r1.work_units_used > 0);
    // Zero Goodhart collapse: every form floor passes with non-negative margin.
    assert!(r1.after.gates.iter().filter(|g| g.is_form_floor).all(|g| g.passed()), "form floor collapsed: {:?}", r1.after.gates);
    assert!(r1.after.gates.iter().any(|g| g.is_form_floor) && r1.after.gates.iter().any(|g| !g.is_form_floor));
    // Column seated flush on top of 240 mm base (`col_y ~= 0.24`), base_w ~= 0.56, col_r ~= 0.18.
    assert!((r1.best_params["col_y"] - 0.24).abs() < 0.015, "col_y={}", r1.best_params["col_y"]);
    assert!((r1.best_params["base_w"] - 0.56).abs() < 0.03, "base_w={}", r1.best_params["base_w"]);
    assert!((r1.best_params["col_r"] - 0.18).abs() < 0.02, "col_r={}", r1.best_params["col_r"]);

    // Bit-identical determinism across repeated runs.
    assert_eq!((r1.feasible, r1.evals_used, r1.work_units_used), (r2.feasible, r2.evals_used, r2.work_units_used));
    assert_eq!(r1.after.worst_margin.to_bits(), r2.after.worst_margin.to_bits());
    for ((k1, v1), (k2, v2)) in r1.best_params.iter().zip(&r2.best_params) {
        assert_eq!((k1, v1.to_bits()), (k2, v2.to_bits()), "non-deterministic best_param {k1}");
    }
    for (g1, g2) in r1.after.gates.iter().zip(&r2.after.gates) {
        assert_eq!((&g1.name, g1.value.to_bits(), g1.margin.to_bits()), (&g2.name, g2.value.to_bits(), g2.margin.to_bits()));
    }
    for (s1, s2) in r1.sensitivity.iter().zip(&r2.sensitivity) {
        assert_eq!((s1.param.as_ref(), s1.delta.to_bits()), (s2.param.as_ref(), s2.delta.to_bits()));
    }

    // Compact < 1.5 KB JSON contract with all 7 required top-level fields.
    let cj = r1.to_compact_json();
    let s = cj.to_string();
    assert!(s.len() <= COMPACT_FIT_MAX_BYTES, "compact JSON exceeded 1.5 KB ({} B): {s}", s.len());
    for key in ["feasible", "evals_used", "best_params", "ready_to_apply_patch", "before_vs_after", "sensitivity_table", "hotspots"] {
        assert!(cj.get(key).is_some(), "missing required key '{key}' in {s}");
    }
    assert_eq!(s, r2.to_compact_json().to_string(), "compact JSON must be byte-identical");
}

#[test]
fn fail_closed_rejects_over_4_knobs_invalid_bounds_and_one_sided_smoothness() {
    let style = Style::parse(FIT_STYLE).expect("style");
    let five_knobs: Vec<FitKnobSpec> = (0..5).map(|i| FitKnobSpec::new(format!("k{i}"), 0.0, 1.0, 0.5, 0.1)).collect();
    let mk = |params: Vec<FitKnobSpec>, sc: SightScorecard, evals: usize, lam: f64| ModelFitInput {
        recipe_json: PEDESTAL_RECIPE, style: &style, library: None, base_values: &[], seed: None,
        params, scorecard: sc, max_evals: evals, max_work_units: DEFAULT_MAX_WORK_UNITS, lambda_reg: lam, cache: None,
    };

    // > 4 knobs & 0 knobs rejected fail-closed.
    assert!(run_model_fit(&mk(five_knobs, pedestal_scorecard(), 32, 1.0)).is_err());
    assert!(run_model_fit(&mk(vec![], pedestal_scorecard(), 32, 1.0)).is_err());
    // max_evals > 80, lambda_reg <= 0, inverted bounds, out-of-range initial rejected.
    assert!(run_model_fit(&mk(pedestal_knobs(), pedestal_scorecard(), 81, 1.0)).is_err());
    assert!(run_model_fit(&mk(pedestal_knobs(), pedestal_scorecard(), 32, 0.0)).is_err());
    assert!(run_model_fit(&mk(vec![FitKnobSpec::new("base_w", 0.6, 0.4, 0.5, 0.1)], pedestal_scorecard(), 32, 1.0)).is_err());
    assert!(run_model_fit(&mk(vec![FitKnobSpec::new("base_w", 0.3, 0.6, 0.9, 0.1)], pedestal_scorecard(), 32, 1.0)).is_err());

    // Anti-Goodhart: one-sided smoothness-only Custom scorecard MUST be refused!
    let one_sided_sc = SightScorecard::for_profile(ScorecardProfile::Custom)
        .with_custom_gate(CustomGateSpec::DihedralP95Max { name: "p95_dih".into(), mode: FairnessMode::HardSurface, limit_deg: 24.0, scale_deg: 6.0 })
        .with_custom_gate(CustomGateSpec::SharpEdgeRatioMax { name: "sharp".into(), mode: FairnessMode::HardSurface, limit: 0.05, scale: 0.02 });
    let err = run_model_fit(&mk(vec![FitKnobSpec::new("col_y", 0.14, 0.42, 0.36, 0.06)], one_sided_sc, 32, 1.0))
        .expect_err("one-sided smoothness-only scorecard must be refused");
    assert!(err.contains("anti-Goodhart") && err.contains("form-preservation floor"), "unexpected err: {err}");

    // MCP sight_measure mode="model_fit" parsing inside nested `opts` (zero schema bloat).
    let defs = definitions();
    assert_eq!(defs.len(), 9);
    let ok = parse("sight_measure", &Json::parse(r#"{"mode":"model_fit","target_a":"/prop","opts":{"profile":"hard_surface_fast","max_evals":32,"lambda_reg":1.5,"params":[{"name":"col_y","min":0.1,"max":0.5,"initial":0.35,"step":0.05}]}}"#).unwrap()).unwrap().unwrap();
    let SightLabCall::Measure(ms) = ok else { panic!("expected measure") };
    assert!(matches!(ms.mode, MeasureMode::ModelFit(_)));
    assert!(parse("sight_measure", &Json::parse(r#"{"mode":"model_fit","target_a":"/prop","opts":{"params":[{"name":"a","min":0,"max":1},{"name":"b","min":0,"max":1},{"name":"c","min":0,"max":1},{"name":"d","min":0,"max":1},{"name":"e","min":0,"max":1}]}}"#).unwrap()).unwrap().is_err());
    assert!(parse("sight_measure", &Json::parse(r#"{"mode":"model_fit","target_a":"/prop","opts":{"max_evals":81,"params":[{"name":"a","min":0,"max":1}]}}"#).unwrap()).unwrap().is_err());
}

#[test]
fn json_path_knob_l2_regularization_and_all_builtin_profiles_two_sided() {
    let style = Style::parse(FIT_STYLE).expect("style");
    let cache = StageCache::with_defaults();

    // 1. Direct JSON-path knob (`parts[1].ops[0].by[1]`) seats hovering cap flush on 200 mm base.
    let sc_path = SightScorecard::for_profile(ScorecardProfile::Custom)
        .with_custom_gate(CustomGateSpec::ContactGapMax { name: "cap_gap_mm".into(), part_a: "bronze".into(), part_b: "steel".into(), limit_mm: 2.0, scale_mm: 2.0 })
        .with_custom_gate(CustomGateSpec::ContactPenMax { name: "cap_pen_mm".into(), part_a: "bronze".into(), part_b: "steel".into(), limit_mm: 1.5, scale_mm: 2.0 })
        .with_custom_gate(CustomGateSpec::PartAxisSpan { name: "cap_h_min".into(), part: "bronze".into(), axis: 1, polarity: GatePolarity::Min, limit_mm: 250.0, scale_mm: 20.0, is_form_floor: true });
    let fit_path = run_model_fit(&ModelFitInput {
        recipe_json: JSON_PATH_RECIPE, style: &style, library: None, base_values: &[], seed: Some(1),
        params: vec![FitKnobSpec::new("parts[1].ops[0].by[1]", 0.12, 0.36, 0.31, 0.04)],
        scorecard: sc_path, max_evals: 36, max_work_units: DEFAULT_MAX_WORK_UNITS, lambda_reg: 1.0, cache: Some(&cache),
    }).expect("json path fit");
    assert!(fit_path.feasible, "json-path fit should seat cap flush: {fit_path:?}");
    assert!((fit_path.best_params["parts[1].ops[0].by[1]"] - 0.20).abs() < 0.015);

    // 2. L2 regularization favors minimal nudge from artist initial value on a wide feasible band.
    let wide_sc = SightScorecard::for_profile(ScorecardProfile::HardSurfaceFast)
        .with_custom_gate(CustomGateSpec::PartAxisSpan { name: "w_min".into(), part: "steel".into(), axis: 0, polarity: GatePolarity::Min, limit_mm: 400.0, scale_mm: 50.0, is_form_floor: true })
        .with_custom_gate(CustomGateSpec::PartAxisSpan { name: "w_max".into(), part: "steel".into(), axis: 0, polarity: GatePolarity::Max, limit_mm: 700.0, scale_mm: 50.0, is_form_floor: false });
    let near_lo = run_model_fit(&ModelFitInput {
        recipe_json: PEDESTAL_RECIPE, style: &style, library: None, base_values: &[], seed: Some(1),
        params: vec![FitKnobSpec::new("base_w", 0.35, 0.75, 0.45, 0.05)],
        scorecard: wide_sc.clone(), max_evals: 24, max_work_units: DEFAULT_MAX_WORK_UNITS, lambda_reg: 25.0, cache: Some(&cache),
    }).expect("near_lo");
    let near_hi = run_model_fit(&ModelFitInput {
        recipe_json: PEDESTAL_RECIPE, style: &style, library: None, base_values: &[], seed: Some(1),
        params: vec![FitKnobSpec::new("base_w", 0.35, 0.75, 0.65, 0.05)],
        scorecard: wide_sc, max_evals: 24, max_work_units: DEFAULT_MAX_WORK_UNITS, lambda_reg: 25.0, cache: Some(&cache),
    }).expect("near_hi");
    assert!(near_lo.feasible && near_hi.feasible && near_lo.best_params["base_w"] < near_hi.best_params["base_w"]);

    // 3. All 5 built-in ScorecardProfiles always emit valid two-sided gate lists.
    let bp = BuildParams { geometry_only: true, ..BuildParams::new(&style) };
    let cm = build_with_cache(CREATURE_RECIPE, &bp, &cache).expect("creature");
    let cir = AssetIR::from_specula_model(&cm, None).expect("creature ir");
    for prof in [ScorecardProfile::HumanHeadFast, ScorecardProfile::HumanBodyFast, ScorecardProfile::CreatureFast, ScorecardProfile::HardSurfaceFast, ScorecardProfile::FoliagePropFast] {
        let res = SightScorecard::for_profile(prof).evaluate(&cir, &cir.geometry.positions);
        validate_two_sided(&res.gates).unwrap_or_else(|e| panic!("built-in profile {prof:?} must be two-sided: {e}"));
    }

    // 4. Stage-cache reuse (`geometry_only: true`) on a misaligned rigged human + belt prop, plus
    //    deterministic `max_work_units` budget capping.
    let human_prop = r##"{
      "recipe": 1, "name": "fit_human_prop", "lods": [],
      "params": { "spear_y": { "default": 0.35, "min": 0.0, "max": 0.85 } },
      "rig": { "homo": { "sex": "male", "stature": 1.80, "build": -0.2, "age": 22, "expressions_full": false, "hands": false } },
      "parts": [
        { "name": "body", "material": "skin",
          "shape": { "op": "homo_body", "sex": "male", "stature": 1.80, "build": -0.2, "age": 22, "subdiv": 0, "head_detail": false, "expressions_full": false, "hands": false, "surface_tier": "parts" } },
        { "name": "plinth", "material": "bronze",
          "shape": { "op": "cylinder", "radius": 0.22, "height": 0.18, "sides": 14 },
          "ops": [{ "op": "move", "by": [0.0, "spear_y", 0.0] }] }
      ]
    }"##;
    let h_cache = StageCache::with_defaults();
    let sc_h = SightScorecard::for_profile(ScorecardProfile::Custom)
        .with_ground_y(0.0)
        .with_custom_gate(CustomGateSpec::ContactGapMax { name: "plinth_ground_gap".into(), part_a: "bronze".into(), part_b: "__ground__".into(), limit_mm: 2.0, scale_mm: 2.0 })
        .with_custom_gate(CustomGateSpec::ContactPenMax { name: "plinth_ground_pen".into(), part_a: "bronze".into(), part_b: "__ground__".into(), limit_mm: 1.5, scale_mm: 2.0 })
        .with_custom_gate(CustomGateSpec::PartAxisSpan { name: "body_h_min".into(), part: "skin".into(), axis: 1, polarity: GatePolarity::Min, limit_mm: 1650.0, scale_mm: 50.0, is_form_floor: true });
    let t_h = Instant::now();
    let h_fit = run_model_fit(&ModelFitInput {
        recipe_json: human_prop, style: &style, library: None, base_values: &[], seed: Some(3),
        params: vec![FitKnobSpec::new("spear_y", 0.0, 0.70, 0.35, 0.12)],
        scorecard: sc_h.clone(), max_evals: 24, max_work_units: DEFAULT_MAX_WORK_UNITS, lambda_reg: 1.0, cache: Some(&h_cache),
    }).expect("human+prop fit");
    let took_human = t_h.elapsed();
    // Quiet dev-profile measurement: ~4200 ms (cold homo_body + 24 cached evals) -> 5x budget = 21_000 ms.
    assert!(
        took_human < specula_core::speed_budget(Duration::from_millis(21_000)),
        "human+prop fit took {took_human:?}"
    );
    assert!(h_fit.feasible && h_cache.stats().hits_for(StageId::RigSkinWeights) >= 3, "expected stage_cache Stage 3 hits: {:?}", h_cache.stats());
    assert!(h_fit.best_params["spear_y"].abs() < 0.02, "plinth should seat at y=0, got {}", h_fit.best_params["spear_y"]);
    // Tight `max_work_units = 1` halts inner builds deterministically right after initial eval.
    let capped = run_model_fit(&ModelFitInput {
        recipe_json: PEDESTAL_RECIPE, style: &style, library: None, base_values: &[], seed: Some(7),
        params: pedestal_knobs(), scorecard: pedestal_scorecard(),
        max_evals: DEFAULT_MAX_EVALS, max_work_units: 1, lambda_reg: DEFAULT_LAMBDA_REG, cache: None,
    }).expect("work-capped fit");
    assert!(!capped.feasible && capped.after == capped.before && capped.best_params == capped.initial_params);
}

#[test]
fn cooperative_cancellation_and_deferred_job_tickets_prevent_orphaned_fits() {
    let style = Style::parse(FIT_STYLE).expect("style");

    // 1. Explicit `AtomicBool` cancel token aborts before running any candidate build.
    let cancel_flag = AtomicBool::new(true);
    let inp = ModelFitInput {
        recipe_json: PEDESTAL_RECIPE, style: &style, library: None, base_values: &[], seed: Some(7),
        params: pedestal_knobs(), scorecard: pedestal_scorecard(),
        max_evals: DEFAULT_MAX_EVALS, max_work_units: DEFAULT_MAX_WORK_UNITS,
        lambda_reg: DEFAULT_LAMBDA_REG, cache: None,
    };
    let err = run_model_fit_cancellable(&inp, Some(&cancel_flag)).expect_err("cancelled token must abort");
    assert!(err.contains("cancelled"), "expected cancellation message, got: {err}");

    // 2. Thread-local `specula_model::work::cancel_on` aborts `run_model_fit` immediately too.
    let tl_flag = Arc::new(AtomicBool::new(true));
    {
        let _guard = specula_model::work::cancel_on(Arc::clone(&tl_flag));
        let err_tl = run_model_fit(&inp).expect_err("work::cancelled() must abort run_model_fit");
        assert!(err_tl.contains("cancelled"), "expected work::CANCELLED, got: {err_tl}");
    }

    // 3. Deferred `jobs::Reply` ticket (`wait_s: 0`), owner-only poll/cancel, and disconnect cleanup.
    let (tools, rx) = Tools::new_detached(Vec::new());
    let tools = tools.with_tools_default_all(true);
    let sess_a = SessionInfo { id: "fit-sess-a".into(), client_name: "a".into(), client_version: "1".into(), protocol_version: "2025-11-25".into(), ..Default::default() };
    let sess_b = SessionInfo { id: "fit-sess-b".into(), client_name: "b".into(), client_version: "1".into(), protocol_version: "2025-11-25".into(), ..Default::default() };
    let sess_c = SessionInfo { id: "fit-sess-c".into(), client_name: "c".into(), client_version: "1".into(), protocol_version: "2025-11-25".into(), ..Default::default() };
    for s in [&sess_a, &sess_b, &sess_c] {
        tools.session_opened(s, "").expect("open session");
    }
    let text_of = |out: &ToolOutput| -> Json {
        let txt = out.content.iter().find_map(|c| if let Content::Text(t) = c { Some(t.as_str()) } else { None }).expect("text");
        Json::parse(txt).unwrap_or_else(|e| panic!("invalid JSON '{txt}': {e}"))
    };

    let start_args = Json::parse(r#"{"mode":"model_fit","target_a":"/prop","opts":{"wait_s":0,"params":[{"name":"col_y","min":0.1,"max":0.5,"initial":0.35,"step":0.05}]}}"#).unwrap();
    let ticket_out = tools.call(&sess_a, "sight_measure", &start_args);
    assert!(!ticket_out.is_error, "deferred ticket must not be an error: {ticket_out:?}");
    let ticket = text_of(&ticket_out);
    assert_eq!(ticket.get("status").and_then(Json::as_str), Some("running"));
    let job_id = ticket.get("job").and_then(Json::as_u64).expect("job id");

    // Another session (`sess_b`) cannot read or cancel `sess_a`'s job (`not_job_owner`).
    let b_poll = tools.call(&sess_b, "sight_measure", &Json::parse(&format!(r#"{{"mode":"model_fit","opts":{{"job":{job_id}}}}}"#)).unwrap());
    assert!(b_poll.is_error && text_of(&b_poll).get("error").and_then(Json::as_str) == Some("not_job_owner"));
    let b_cancel = tools.call(&sess_b, "sight_measure", &Json::parse(&format!(r#"{{"mode":"model_fit","opts":{{"cancel":true,"job":{job_id}}}}}"#)).unwrap());
    assert!(b_cancel.is_error && text_of(&b_cancel).get("error").and_then(Json::as_str) == Some("not_job_owner"));

    // Engine answers via `jobs::Reply`, and `sess_a` polls `{job: job_id}` to retrieve the result.
    assert!(rx.recv_and_reply(ToolOutput::text(r#"{"feasible":true,"evals_used":5}"#), specula_core::HANG_BOUND));
    let a_done = tools.call(&sess_a, "sight_measure", &Json::parse(&format!(r#"{{"mode":"model_fit","opts":{{"job":{job_id}}}}}"#)).unwrap());
    assert!(!a_done.is_error);
    assert_eq!(text_of(&a_done).get("feasible").and_then(Json::as_bool), Some(true));

    // Owner cancellation sets cooperative cancel on an active deferred job.
    let t2 = text_of(&tools.call(&sess_a, "sight_measure", &start_args));
    let job2 = t2.get("job").and_then(Json::as_u64).expect("job 2");
    let c_out = tools.call(&sess_a, "sight_measure", &Json::parse(&format!(r#"{{"mode":"model_fit","opts":{{"cancel":true,"job":{job2}}}}}"#)).unwrap());
    assert!(!c_out.is_error && text_of(&c_out).get("cancelled").and_then(Json::as_u64) == Some(1));
    assert!(rx.recv_and_reply(ToolOutput::error(r#"{"error":"cancelled","message":"cancelled"}"#), specula_core::HANG_BOUND));

    // Closing an unnamed session immediately cancels and drops its active fit job (no orphans).
    let t3 = text_of(&tools.call(&sess_c, "sight_measure", &start_args));
    let job3 = t3.get("job").and_then(Json::as_u64).expect("job 3");
    tools.session_closed(&sess_c.id);
    let after_close = tools.call(&sess_c, "sight_measure", &Json::parse(&format!(r#"{{"mode":"model_fit","opts":{{"job":{job3}}}}}"#)).unwrap());
    assert!(after_close.is_error && text_of(&after_close).get("error").and_then(Json::as_str) == Some("unknown_job"));
}
