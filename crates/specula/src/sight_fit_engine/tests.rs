use super::*;
use specula_model::{build_with_cache, StageCache, Style};
use specula_sight::{ScorecardProfile, SightScorecard, SpecRule, SpecRuleKind, SpecSheetV1};

const HOMO_FIT_STYLE: &str = r##"{"style":"homo_fit","materials":{"skin":{"color":"#b3907c","roughness":0.78,"specular":0.22}}}"##;

const RIGGED_HOMO_RECIPE: &str = r##"{
  "recipe": 1, "name": "fit_rigged_homo", "lods": [],
  "rig": { "homo": { "sex": "male", "stature": 1.70, "build": -0.15, "age": 24, "expressions_full": false, "hands": false } },
  "parts": [
    { "name": "body", "material": "skin",
      "shape": { "op": "homo_body", "sex": "male", "stature": 1.70, "build": -0.15, "age": 24, "subdiv": 0, "head_detail": false, "expressions_full": false, "hands": false, "surface_tier": "parts" } }
  ]
}"##;

#[test]
fn set_json_number_path_mirrors_homo_stature_build_and_age_onto_literal_rig_homo() {
    let mut doc = Json::parse(RIGGED_HOMO_RECIPE).expect("valid recipe json");
    set_json_number_path(&mut doc, "parts[0].shape.stature", 1.82).expect("patch stature");
    set_json_number_path(&mut doc, "parts[0].shape.build", 0.25).expect("patch build");
    set_json_number_path(&mut doc, "parts[0].shape.age", 34.0).expect("patch age");

    let rig_homo = doc.get("rig").and_then(|r| r.get("homo")).expect("rig.homo");
    assert_eq!(rig_homo.get("stature").and_then(Json::as_f64), Some(1.82));
    assert_eq!(rig_homo.get("build").and_then(Json::as_f64), Some(0.25));
    assert_eq!(rig_homo.get("age").and_then(Json::as_f64), Some(34.0));

    // Non-literal expression string on `rig.homo` is never overwritten by literal path mirroring.
    let expr_rec = r##"{"params":{"st":{"default":1.75}},"rig":{"homo":{"sex":"male","stature":"st"}},"parts":[{"name":"body","material":"skin","shape":{"op":"homo_body","sex":"male","stature":1.75}}]}"##;
    let mut expr_doc = Json::parse(expr_rec).unwrap();
    set_json_number_path(&mut expr_doc, "parts[0].shape.stature", 1.80).unwrap();
    assert_eq!(expr_doc.get("rig").and_then(|r| r.get("homo")).and_then(|h| h.get("stature")).and_then(Json::as_str), Some("st"));
}

#[test]
fn human_body_fast_model_fit_derives_skeleton_and_syncs_rig_homo_across_json_path_sweep() {
    let style = Style::parse(HOMO_FIT_STYLE).expect("style");
    let cache = StageCache::with_defaults();

    // Confirm `AssetIR::from_specula_model(&model, None)` derives `ir.skeleton.is_some()` from `model.rig`.
    let bp = BuildParams { geometry_only: true, ..BuildParams::new(&style) };
    let built = build_with_cache(RIGGED_HOMO_RECIPE, &bp, &cache).expect("build homo_body");
    assert!(built.rig.is_some(), "rigged homo_body must emit model.rig");
    let ir = AssetIR::from_specula_model(&built, None).expect("AssetIR bridge");
    assert!(ir.skeleton.is_some(), "AssetIR::from_specula_model(&model, None) must derive ir.skeleton");

    // Sweep `parts[0].shape.stature` under `HumanBodyFast` + a `bone:head` rule (which requires `ir.skeleton.is_some()`!).
    let sheet = SpecSheetV1 {
        name: "stature_bone_check".into(),
        rules: vec![SpecRule {
            id: "head_joint_h".into(),
            label: "head bone height".into(),
            kind: SpecRuleKind::DistanceMm {
                a: "bone:head".into(),
                b: "point:0,0,0".into(),
                target_mm: 1580.0,
                tol_mm: 90.0,
            },
        }],
    };
    let sc = SightScorecard::for_profile(ScorecardProfile::HumanBodyFast).with_spec_sheet(sheet);
    let fit = run_model_fit(&ModelFitInput {
        recipe_json: RIGGED_HOMO_RECIPE,
        style: &style,
        library: None,
        base_values: &[],
        seed: Some(11),
        params: vec![FitKnobSpec::new("parts[0].shape.stature", 1.68, 1.88, 1.70, 0.08)],
        scorecard: sc,
        max_evals: 8,
        max_work_units: DEFAULT_MAX_WORK_UNITS,
        lambda_reg: DEFAULT_LAMBDA_REG,
        cache: Some(&cache),
    })
    .expect("HumanBodyFast model_fit with parts[0].shape.stature must sync rig.homo without mismatch");

    assert!(fit.evals_used >= 2, "expected multiple synced stature builds, got {}", fit.evals_used);
    // Bone-dependent rule `head_joint_h_min` proves `ir.skeleton.is_some()` inside `run_model_fit` (`actual > 1400 mm`, not 0.0).
    let head_gate = fit.after.gates.iter().find(|g| g.name == "head_joint_h_min").expect("bone:head gate");
    assert!(head_gate.value > 1400.0 && head_gate.passed(), "bone:head rule did not resolve skeleton: {head_gate:?}");
    // Limb relief gates from `HumanBodyFast` (`biceps_to_forearm_ratio`) are active (not skipped due to missing skeleton).
    assert!(
        fit.after.gates.iter().any(|g| g.name == "biceps_to_forearm_ratio"),
        "expected skeleton-backed arm relief gates in HumanBodyFast: {:?}",
        fit.after.gates
    );
}
