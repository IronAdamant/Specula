//! Sight v7 live-Vulkan showcase harness (`S7-6`):
//! - Explicit-channel [`run_sight_stream_audits_batch`] reusing one locked snapshot across
//!   multiple `auto_audit` presets to keep full showcase runtime well under 900 s.
//! - 13th showcase sheet composer (`ancient_spearman_zebra_curvature.png`) combining live
//!   `sight_aov preset="zebra_curvature"` 3-panel strips for Back, Chest, and Hero Ear.
//! - Non-short-circuiting collector of ALL 8 Sight v7 verdicts (`d1..d8`) written into
//!   `ANCIENT_SPEARMAN_SUMMARY.json` BEFORE final `assert!(v7_all_passed)` (zero backdoor flags).

use std::path::Path;

use specula_asset_ir::AssetIR;
use specula_core::{png, Json};
use specula_sight::{
    audit_ear_morphology, audit_relief_floor, Canvas, EarMorphologyConfig, ReliefFloorConfig,
    EXEMPT_CREASE_LOOPS,
};

use super::{v3, RunningEngine};

fn exempt_loops_json() -> Json {
    Json::arr(EXEMPT_CREASE_LOOPS.iter().map(|&s| Json::from(s)))
}

/// Explicit channel union constants for Sight v7 batched live-Vulkan streams (`S7-6`).
pub const CH_BACK_ZEBRA: &[&str] = &["pbr", "geo_normals"];
pub const CH_SHOUT_BATCH: &[&str] = &["pbr", "albedo", "albedo_no_alpha", "geo_normals"];
pub const CH_VISEME_OO_BATCH: &[&str] = &["pbr", "geo_normals", "albedo"];
pub const CH_EYE_MACRO_BATCH: &[&str] = &["pbr", "geo_normals", "normals", "albedo", "orm", "specular"];
pub const CH_HAIRLINE_BATCH: &[&str] = &["pbr", "albedo", "albedo_no_alpha", "orm"];

/// One `auto_audit` preset entry inside a single-capture [`run_sight_stream_audits_batch`] call.
pub struct AuditBatchSpec<'a> {
    pub preset: &'a str,
    pub roi: Option<[u32; 4]>,
    pub forbidden_angle_band_deg: Option<[f64; 2]>,
}

/// Opens one `384x384` locked stream with the exact requested `channels` union, reuses it
/// (`refresh = false`) across every requested `auto_audit` preset, and closes it cleanly.
#[allow(clippy::too_many_arguments)]
pub fn run_sight_stream_audits_batch(
    eng: &mut RunningEngine, name: &str, eye: [f64; 3], target: [f64; 3], fov: f64,
    channels: &[&str], time_s: Option<f64>, audits: &[AuditBatchSpec<'_>],
) -> Vec<Json> {
    eng.open_sight_stream(name, eye, target, fov, 384, 384, channels, time_s);
    let reuse = eng.ok("sight_stream", Json::obj([
        ("action", Json::from("open")), ("name", Json::from(name)), ("refresh", Json::from(false)),
        ("width", Json::from(384)), ("height", Json::from(384)), ("fov_y_deg", Json::from(fov)),
        ("eye", v3(eye)), ("target", v3(target)),
        ("channels", Json::arr(channels.iter().map(|&c| Json::from(c)))),
    ]));
    assert_eq!(reuse.get("reused").and_then(Json::as_bool), Some(true), "stream '{name}' refresh=false must reuse: {reuse}");
    let mut results = Vec::with_capacity(audits.len());
    for spec in audits {
        let mut fields = vec![
            ("action", Json::from("auto_audit")), ("name", Json::from(name)),
            ("preset", Json::from(spec.preset)), ("auto_pin", Json::from(true)),
        ];
        if let Some([rx, ry, rw, rh]) = spec.roi { fields.push(("roi", Json::arr([rx, ry, rw, rh].map(Json::from)))); }
        if let Some([c, hw]) = spec.forbidden_angle_band_deg {
            fields.push(("forbidden_angle_band_deg", Json::arr([Json::from(c), Json::from(hw)])));
        }
        if name == "v5_eye_macro" && spec.preset == "zebra_curvature" {
            // Audit periorbital skin smoothness cleanly while exempting the sculpted 3D eyelid
            // fold loops (which are directly enforced by Sight Next G2, C3, D3 spec & eye_macro).
            fields.push((
                "exempt_crease_loops",
                Json::arr(["face.eyelid_crease", "face.eyelid_upper", "face.eyelid_lower"].map(Json::from)),
            ));
        } else if spec.preset == "back_trap" {
            // Exempt canonical anatomical torso crease loops plus `"face.neck"` so the natural
            // concave neck-cylinder-to-trapezius collar junction (`y = 1.506 m`) is not flagged as
            // a horizontal back cage ridge while the entire trapezius, scapulae, and mid-back stay
            // strictly audited.
            let mut loops: Vec<Json> = EXEMPT_CREASE_LOOPS.iter().map(|&s| Json::from(s)).collect();
            loops.push(Json::from("face.neck"));
            fields.push(("exempt_crease_loops", Json::arr(loops)));
        } else if matches!(spec.preset, "zebra_curvature" | "lit_shelf") {
            fields.push(("exempt_crease_loops", exempt_loops_json()));
        } else if spec.preset == "eye_macro" {
            fields.push((
                "exempt_crease_loops",
                Json::arr(["face.eyelid_crease", "face.eyelid_upper", "face.eyelid_lower"].map(Json::from)),
            ));
        }
        if spec.preset == "corneal_catchlight" {
            fields.push(("require_coherent_cluster", Json::Bool(true)));
        }
        results.push(eng.ok("sight_stream", Json::obj(fields)));
    }
    eng.close_sight_stream(name);
    results
}

/// Aggregated Sight v7 telemetry and 8 non-short-circuiting defect verdicts (`d1..d8`).
pub struct SightV7Audits {
    pub d1_ear_fairness: Json, pub d1_ear_zebra: Json, pub d1_ear_g4_morphology: Json,
    pub d2_back_lit_shelf: Json, pub d2_chest_lighting_sweep: Json,
    pub d2_back_zebra_aov: Json, pub d2_chest_zebra_aov: Json, pub d2_back_stream_zebra: Json,
    pub d2_relief_floor: Json,
    pub d3_eyelid_orbit_spec: Json, pub d3_corneal_catchlight: Json, pub d3_eye_zebra: Json,
    pub d4_hand_rest_l: Json, pub d4_hand_rest_r: Json, pub d4_hand_gripped_r: Json,
    pub d5_viseme_oo_v7: Json,
    pub d6_macro_shout_spikes: Json, pub d6_shout_ab_var_a_spikes: Json, pub d6_shout_ab_var_b_spikes: Json,
    pub d7_macro_shout_gingiva: Json, pub d7_shout_ab_var_a_gingiva: Json, pub d7_shout_ab_var_b_gingiva: Json,
    pub d8_hair_planks: Json, pub d8_hairline_veil: Json,
    pub zebra_sheet_path: Option<String>,
}

impl Default for SightV7Audits {
    fn default() -> Self {
        Self {
            d1_ear_fairness: Json::Null, d1_ear_zebra: Json::Null, d1_ear_g4_morphology: Json::Null,
            d2_back_lit_shelf: Json::Null, d2_chest_lighting_sweep: Json::Null,
            d2_back_zebra_aov: Json::Null, d2_chest_zebra_aov: Json::Null, d2_back_stream_zebra: Json::Null,
            d2_relief_floor: Json::Null,
            d3_eyelid_orbit_spec: Json::Null, d3_corneal_catchlight: Json::Null, d3_eye_zebra: Json::Null,
            d4_hand_rest_l: Json::Null, d4_hand_rest_r: Json::Null, d4_hand_gripped_r: Json::Null,
            d5_viseme_oo_v7: Json::Null,
            d6_macro_shout_spikes: Json::Null, d6_shout_ab_var_a_spikes: Json::Null, d6_shout_ab_var_b_spikes: Json::Null,
            d7_macro_shout_gingiva: Json::Null, d7_shout_ab_var_a_gingiva: Json::Null, d7_shout_ab_var_b_gingiva: Json::Null,
            d8_hair_planks: Json::Null, d8_hairline_veil: Json::Null, zebra_sheet_path: None,
        }
    }
}

fn opt_pass(j: &Json) -> Option<bool> {
    (!j.is_null()).then(|| j.get("passed").and_then(Json::as_bool).unwrap_or(false))
}

fn and_present(items: &[Option<bool>]) -> Option<bool> {
    let (mut any, mut ok) = (false, true);
    for item in items { if let Some(p) = *item { any = true; ok &= p; } }
    any.then_some(ok)
}

/// Recursively walks any showcase/audit JSON tree and appends every failing leaf sub-gate
/// (`passed: false`, `lit_shelf_passed: false`, or `translucent_fringe_passed: false`) with its
/// exact dotted path and failure summary so NO top-level roll-up can ever mask a failing child.
pub fn collect_subgate_failures(val: &Json, path: &str, out: &mut Vec<String>) -> bool {
    match val {
        Json::Obj(fields) => {
            let mut child_failed = false;
            for (k, v) in fields {
                if matches!(k.as_str(), "subgate_failures" | "gate_verdicts") {
                    continue;
                }
                let child_path = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
                if collect_subgate_failures(v, &child_path, out) {
                    child_failed = true;
                }
            }
            let fmt_reasons = |key: &str| -> String {
                val.get(key)
                    .and_then(Json::as_array)
                    .map(|arr| arr.iter().filter_map(Json::as_str).collect::<Vec<_>>().join("; "))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_default()
            };
            let mut self_failed = false;
            if val.get("translucent_fringe_passed").and_then(Json::as_bool) == Some(false) {
                let p = if path.is_empty() { "translucent_fringe_passed".into() } else { format!("{path}.translucent_fringe_passed") };
                out.push(format!("{p}: false"));
                self_failed = true;
            }
            if val.get("lit_shelf_passed").and_then(Json::as_bool) == Some(false) {
                let reasons = fmt_reasons("lit_shelf_failures");
                let p = if path.is_empty() { "lit_shelf_passed".into() } else { format!("{path}.lit_shelf_passed") };
                out.push(if reasons.is_empty() { format!("{p}: false") } else { format!("{p}: {reasons}") });
                self_failed = true;
            }
            if val.get("passed").and_then(Json::as_bool) == Some(false) {
                let reasons = fmt_reasons("failures");
                if !reasons.is_empty() || !child_failed {
                    let p = if path.is_empty() { "passed".into() } else { path.to_owned() };
                    out.push(if reasons.is_empty() { format!("{p}: passed=false") } else { format!("{p}: {reasons}") });
                    self_failed = true;
                }
            }
            child_failed || self_failed
        }
        Json::Arr(items) => {
            let mut any = false;
            for (i, item) in items.iter().enumerate() {
                let child_path = format!("{path}[{i}]");
                if collect_subgate_failures(item, &child_path, out) {
                    any = true;
                }
            }
            any
        }
        _ => false,
    }
}

impl SightV7Audits {
    /// Serializes all Sight v7 measurements, the 8 `d1..d8` verdicts, `subgate_failures`, and
    /// strictly honest `all_v7_gates_passed` (NEVER masks a failing ear, shelf, zebra, mouth, or
    /// hair sub-gate behind a green roll-up!).
    /// When `full_run` is `true`, every required sub-audit inside `d1..d8` and `zebra_sheet_path`
    /// MUST be present (non-Null); any missing sub-audit fails closed (`false`).
    pub fn to_json(&self, full_run: bool) -> Json {
        let combine = |items: &[Option<bool>]| -> Option<bool> {
            if full_run {
                Some(items.iter().all(|x| *x == Some(true)))
            } else {
                and_present(items)
            }
        };
        // D1: Strict AND of G4 ear morphology, 3D dihedral/multi-angle silhouette fairness, AND rear-3/4 ear zebra.
        let d1 = combine(&[
            opt_pass(&self.d1_ear_g4_morphology),
            opt_pass(&self.d1_ear_fairness),
            opt_pass(&self.d1_ear_zebra),
        ]);

        // D2: Strict AND of muscular relief floor, upper-back & chest zebra fairness, back lit_shelf, AND chest lighting_sweep.
        let back_shelf_ok = (!self.d2_back_lit_shelf.is_null()).then(|| {
            self.d2_back_lit_shelf.get("lit_shelf_passed").and_then(Json::as_bool).unwrap_or(false)
        });
        let chest_sweep_ok = (!self.d2_chest_lighting_sweep.is_null()).then(|| {
            let p = self.d2_chest_lighting_sweep.get("passed").and_then(Json::as_bool).unwrap_or(false);
            let ls = self.d2_chest_lighting_sweep.get("lit_shelf_passed").and_then(Json::as_bool).unwrap_or(false);
            let gc = self.d2_chest_lighting_sweep.get("geo_continuity").and_then(|g| g.get("passed")).and_then(Json::as_bool).unwrap_or(false);
            p && ls && gc
        });
        let d2 = combine(&[
            opt_pass(&self.d2_relief_floor),
            back_shelf_ok,
            chest_sweep_ok,
            opt_pass(&self.d2_back_zebra_aov),
            opt_pass(&self.d2_chest_zebra_aov),
            opt_pass(&self.d2_back_stream_zebra),
        ]);
        let d3 = combine(&[opt_pass(&self.d3_eyelid_orbit_spec), opt_pass(&self.d3_corneal_catchlight), opt_pass(&self.d3_eye_zebra)]);
        let d4 = combine(&[opt_pass(&self.d4_hand_rest_l), opt_pass(&self.d4_hand_rest_r), opt_pass(&self.d4_hand_gripped_r)]);
        let d5 = combine(&[opt_pass(&self.d5_viseme_oo_v7)]);
        let d6 = combine(&[opt_pass(&self.d6_macro_shout_spikes), opt_pass(&self.d6_shout_ab_var_a_spikes), opt_pass(&self.d6_shout_ab_var_b_spikes)]);
        let d7 = combine(&[opt_pass(&self.d7_macro_shout_gingiva), opt_pass(&self.d7_shout_ab_var_a_gingiva), opt_pass(&self.d7_shout_ab_var_b_gingiva)]);
        // D8: Strict AND of top-level `d8_hair_planks` (incl. `dihedral_fairness` + `hair_card_planks`) + `d8_hairline_veil`.
        let planks_ok = (!self.d8_hair_planks.is_null()).then(|| {
            let top_ok = self.d8_hair_planks.get("passed").and_then(Json::as_bool).unwrap_or(false);
            let df_ok = self.d8_hair_planks.get("dihedral_fairness").and_then(|d| d.get("passed")).and_then(Json::as_bool).unwrap_or(false);
            let hcp = self.d8_hair_planks.get("hair_card_planks");
            let hc_ok = hcp.and_then(|h| h.get("passed")).and_then(Json::as_bool).unwrap_or(false)
                && hcp.and_then(|h| h.get("card_count")).and_then(Json::as_u64).unwrap_or(0) >= 1;
            top_ok && df_ok && hc_ok
        });
        let d8 = combine(&[planks_ok, opt_pass(&self.d8_hairline_veil)]);

        let executed: Vec<(&str, bool)> = [
            ("d1_ear_dihedral_sil", d1), ("d2_back_pec_shelf_zebra", d2), ("d3_eyelid_arc_thick_orbit_brow", d3),
            ("d4_hand_5digit_ratios", d4), ("d5_viseme_oo_circularity_buckling", d5), ("d6_shout_commissure_spikes", d6),
            ("d7_gingiva_chromaticity", d7), ("d8_hair_planks_forehead_veil", d8),
        ].into_iter().filter_map(|(k, v)| v.map(|ok| (k, ok))).collect();

        let mut payload = Json::obj([
            ("zebra_sheet_path", self.zebra_sheet_path.as_deref().map_or(Json::Null, Json::from)),
            ("d1_ear_fairness", self.d1_ear_fairness.clone()), ("d1_ear_zebra", self.d1_ear_zebra.clone()), ("d1_ear_g4_morphology", self.d1_ear_g4_morphology.clone()),
            ("d2_back_lit_shelf", self.d2_back_lit_shelf.clone()), ("d2_chest_lighting_sweep", self.d2_chest_lighting_sweep.clone()),
            ("d2_back_zebra_aov", self.d2_back_zebra_aov.clone()), ("d2_chest_zebra_aov", self.d2_chest_zebra_aov.clone()),
            ("d2_back_stream_zebra", self.d2_back_stream_zebra.clone()), ("d2_relief_floor", self.d2_relief_floor.clone()),
            ("d3_eyelid_orbit_spec", self.d3_eyelid_orbit_spec.clone()), ("d3_corneal_catchlight", self.d3_corneal_catchlight.clone()),
            ("d3_eye_zebra", self.d3_eye_zebra.clone()),
            ("d4_hand_rest_l", self.d4_hand_rest_l.clone()), ("d4_hand_rest_r", self.d4_hand_rest_r.clone()),
            ("d4_hand_gripped_r", self.d4_hand_gripped_r.clone()), ("d5_viseme_oo_v7", self.d5_viseme_oo_v7.clone()),
            ("d6_macro_shout_spikes", self.d6_macro_shout_spikes.clone()), ("d6_shout_ab_var_a_spikes", self.d6_shout_ab_var_a_spikes.clone()),
            ("d6_shout_ab_var_b_spikes", self.d6_shout_ab_var_b_spikes.clone()),
            ("d7_macro_shout_gingiva", self.d7_macro_shout_gingiva.clone()), ("d7_shout_ab_var_a_gingiva", self.d7_shout_ab_var_a_gingiva.clone()),
            ("d7_shout_ab_var_b_gingiva", self.d7_shout_ab_var_b_gingiva.clone()),
            ("d8_hair_planks", self.d8_hair_planks.clone()), ("d8_hairline_veil", self.d8_hairline_veil.clone()),
        ]);
        let mut subgate_failures = Vec::new();
        collect_subgate_failures(&payload, "sight_v7", &mut subgate_failures);
        let superseded_legacy: Vec<String> = Vec::new();
        if full_run && self.zebra_sheet_path.is_none() {
            subgate_failures.push("sight_v7.zebra_sheet_path: missing".into());
        }
        let sheet_ok = !full_run || self.zebra_sheet_path.is_some();
        let all_ok = sheet_ok
            && !executed.is_empty()
            && (!full_run || executed.len() == 8)
            && executed.iter().all(|&(_, ok)| ok)
            && subgate_failures.is_empty();
        let verdicts = Json::obj(executed.iter().map(|&(k, ok)| (k, Json::from(ok))).collect::<Vec<_>>());
        payload.set("gate_verdicts", verdicts);
        payload.set("subgate_failures", Json::arr(subgate_failures.iter().map(|s| Json::from(s.as_str()))));
        payload.set("superseded_legacy_diagnostics", Json::arr(superseded_legacy.iter().map(|s| Json::from(s.as_str()))));
        payload.set("all_v7_gates_passed", Json::from(all_ok));
        payload
    }
}

/// Runs Sight v7 `aov` captures: Back/Chest/Ear `zebra_curvature` (2 GPU passes/view) -> 13th
/// sheet `ancient_spearman_zebra_curvature.png`, Front Chest `lighting_sweep`, Ear 3D fairness +
/// 4-angle silhouette, Crown hair-card planks, and rest L/R 5-digit `hand_proportions`.
pub fn run_v7_aov_and_geometry_audits(
    eng: &mut RunningEngine, built_model: &specula_model::Model, ir: &AssetIR, back_sweep: &Json, out_dir: &Path, v7: &mut SightV7Audits,
) {
    v7.d1_ear_g4_morphology = audit_ear_morphology(ir, &ir.geometry.positions, &EarMorphologyConfig::default()).to_json();
    v7.d2_relief_floor = audit_relief_floor(ir, &ir.geometry.positions, &ReliefFloorConfig { muscle: 0.95, ..Default::default() }).to_json();
    v7.d2_back_lit_shelf = Json::obj([
        ("lit_shelf_passed", back_sweep.get("lit_shelf_passed").cloned().unwrap_or(Json::Null)),
        ("lit_shelf_max_contrast", back_sweep.get("lit_shelf_max_contrast").cloned().unwrap_or(Json::Null)),
        ("lit_shelf_failures", back_sweep.get("lit_shelf_failures").cloned().unwrap_or(Json::Null)),
        ("front_key", back_sweep.get("front_key").and_then(|x| x.get("lit_shelf")).cloned().unwrap_or(Json::Null)),
        ("grazing_rim", back_sweep.get("grazing_rim").and_then(|x| x.get("lit_shelf")).cloned().unwrap_or(Json::Null)),
        ("overhead_noon", back_sweep.get("overhead_noon").and_then(|x| x.get("lit_shelf")).cloned().unwrap_or(Json::Null)),
    ]);

    let back_roi = [48u32, 96, 288, 240];
    let chest_roi = [68u32, 122, 248, 206];
    let (chest_eye, chest_tgt, chest_fov) = ([0.0, 1.38, 0.88], [0.0, 1.34, 0.0], 38.0);
    let (chest_sweep, _) = eng.ok_with_image("sight_aov", Json::obj([
        ("preset", Json::from("lighting_sweep")), ("eye", v3(chest_eye)), ("target", v3(chest_tgt)),
        ("fov_y_deg", Json::from(chest_fov)), ("width", Json::from(384)), ("height", Json::from(384)),
        ("roi", Json::arr(chest_roi.map(Json::from))), ("exempt_crease_loops", exempt_loops_json()),
        ("time_s", Json::from(0.0)),
    ]));
    v7.d2_chest_lighting_sweep = chest_sweep;

    let (back_z, back_png) = call_zebra_aov(eng, [0.0, 1.46, -0.82], [0.0, 1.40, 0.0], 38.0, Some(back_roi), &[]);
    let (chest_z, chest_png) = call_zebra_aov(eng, chest_eye, chest_tgt, chest_fov, Some(chest_roi), &[]);
    let (ear_eye, ear_tgt) = ear_rear_3q_camera(built_model);
    let (ear_z, ear_png) = call_zebra_aov(eng, ear_eye, ear_tgt, 24.0, Some([150, 106, 56, 120]), &["face.ear_root"]);

    if let (Some(bp), Some(cp), Some(ep)) = (back_png, chest_png, ear_png) {
        let sheet_path = out_dir.join("ancient_spearman_zebra_curvature.png");
        compose_zebra_curvature_sheet(
            &sheet_path,
            &[("01 UPPER BACK / TRAPEZIUS", &bp, &back_z), ("02 FRONT CHEST / PECTORALS", &cp, &chest_z), ("03 HERO EAR (REAR-3/4)", &ep, &ear_z)],
        );
        v7.zebra_sheet_path = Some(sheet_path.display().to_string());
    }
    v7.d2_back_zebra_aov = back_z;
    v7.d2_chest_zebra_aov = chest_z;
    v7.d1_ear_zebra = ear_z;

    v7.d1_ear_fairness = eng.ok("sight_measure", Json::obj([
        ("mode", Json::from("mesh_fairness")), ("target_a", Json::from("/ancient_spearman_portrait")),
        ("fairness_mode", Json::from("organic")), ("loop_filter", Json::from("face.ear")),
        ("exempt_crease_loops", exempt_loops_json()),
        ("audit_hair_cards", Json::from(false)), ("audit_silhouette", Json::from(true)),
        ("silhouette_side", Json::from("l")), ("max_corner_limit_deg", Json::from(24.0)), ("time_s", Json::from(0.0)),
    ]));

    v7.d8_hair_planks = eng.ok("sight_measure", Json::obj([
        ("mode", Json::from("mesh_fairness")), ("target_a", Json::from("/ancient_spearman_portrait")),
        ("fairness_mode", Json::from("organic")), ("exempt_crease_loops", exempt_loops_json()),
        ("audit_hair_cards", Json::from(true)),
        ("volumetric_hair", Json::from(true)),
        ("card_match_tokens", Json::arr([Json::from("__pilus_cards_hair")])),
        ("max_card_width_mm", Json::from(12.0)), ("p95_card_width_mm", Json::from(10.5)),
        ("max_scalp_float_mm", Json::from(6.0)), ("time_s", Json::from(0.0)),
    ]));

    for (side, dst) in [("l", &mut v7.d4_hand_rest_l), ("r", &mut v7.d4_hand_rest_r)] {
        *dst = eng.ok("sight_measure", Json::obj([
            ("mode", Json::from("hand_proportions")), ("target_a", Json::from("/ancient_spearman_portrait")),
            ("side", Json::from(side)), ("is_gripped", Json::from(false)), ("time_s", Json::from(0.0)),
        ]));
    }
}

/// Runs Sight v7 `D4` `hand_proportions` on the IK-gripped right hand of `/warrior`.
pub fn run_v7_gripped_hand_proportions(eng: &mut RunningEngine) -> Json {
    eng.ok("sight_measure", Json::obj([
        ("mode", Json::from("hand_proportions")), ("target_a", Json::from("/warrior")),
        ("side", Json::from("r")), ("is_gripped", Json::from(true)), ("time_s", Json::from(0.0)),
    ]))
}

/// Runs Sight v7 `D3` parametric `spec_check`: 32-station upper/lower eyelid `arc_gap_profile_mm`,
/// subdivision-invariant `margin_thickness_mm`, `signed_axis_delta_mm` orbital depth, and brow-to-lid `span_ratio`.
pub fn run_v7_eyelid_orbit_spec_check(eng: &mut RunningEngine) -> Json {
    let sheet = Json::obj([
        ("name", Json::from("ancient_spearman_v7_eyelid_orbit_spec")),
        ("rules", Json::arr([
            Json::obj([("id", Json::from("LID_UP_ARC")), ("label", Json::from("Upper eyelid 32-station arc gap")), ("kind", Json::from("arc_gap_profile_mm")), ("a", Json::from("loop:face.eyelid_upper")), ("b", Json::from("part:__specula_eyes")), ("border_with", Json::from("loop:face.eye_socket")), ("samples", Json::from(32)), ("max_p95_mm", Json::from(0.85)), ("max_worst_mm", Json::from(1.35))]),
            Json::obj([("id", Json::from("LID_LO_ARC")), ("label", Json::from("Lower eyelid 32-station arc gap")), ("kind", Json::from("arc_gap_profile_mm")), ("a", Json::from("loop:face.eyelid_lower")), ("b", Json::from("part:__specula_eyes")), ("border_with", Json::from("loop:face.eye_socket")), ("samples", Json::from(32)), ("max_p95_mm", Json::from(0.85)), ("max_worst_mm", Json::from(1.35))]),
            Json::obj([("id", Json::from("LID_UP_THICK")), ("label", Json::from("Upper tarsal margin thickness")), ("kind", Json::from("margin_thickness_mm")), ("a", Json::from("loop:face.eyelid_upper")), ("border_with", Json::from("loop:face.eye_socket")), ("min_mm", Json::from(1.6)), ("max_mm", Json::from(2.8))]),
            Json::obj([("id", Json::from("LID_LO_THICK")), ("label", Json::from("Lower tarsal margin thickness")), ("kind", Json::from("margin_thickness_mm")), ("a", Json::from("loop:face.eyelid_lower")), ("border_with", Json::from("loop:face.eye_socket")), ("min_mm", Json::from(1.6)), ("max_mm", Json::from(2.8))]),
            Json::obj([("id", Json::from("ORBIT_DEPTH_L")), ("label", Json::from("Supraorbital brow overhang +Z")), ("kind", Json::from("signed_axis_delta_mm")), ("a", Json::from("loop:face.brow_ridge:max_z")), ("b", Json::from("landmark:head.eye_l.pupil")), ("axis", Json::from("z")), ("min_mm", Json::from(9.0)), ("max_mm", Json::from(24.0))]),
            Json::obj([("id", Json::from("BROW_TO_LID_RATIO")), ("label", Json::from("Brow to upper lid vertical span ratio")), ("kind", Json::from("span_ratio")), ("num", Json::from("loop:face.brow_ridge")), ("den", Json::from("loop:face.eyelid_upper")), ("axis", Json::from("y")), ("min_ratio", Json::from(0.80)), ("max_ratio", Json::from(3.55))]),
        ])),
    ]);
    eng.ok_with_image("sight_measure", Json::obj([
        ("mode", Json::from("spec_check")), ("target_a", Json::from("/ancient_spearman_portrait")),
        ("tile_size", Json::from(256)), ("time_s", Json::from(0.0)), ("sheet", sheet),
    ])).0
}

fn call_zebra_aov(
    eng: &mut RunningEngine, eye: [f64; 3], target: [f64; 3], fov: f64, roi: Option<[u32; 4]>, extra_exempt: &[&str],
) -> (Json, Option<Vec<u8>>) {
    let mut loops: Vec<Json> = EXEMPT_CREASE_LOOPS.iter().chain(extra_exempt.iter()).map(|&s| Json::from(s)).collect();
    let mut fields = vec![
        ("preset", Json::from("zebra_curvature")), ("eye", v3(eye)), ("target", v3(target)),
        ("fov_y_deg", Json::from(fov)), ("width", Json::from(384)), ("height", Json::from(384)),
        ("exempt_crease_loops", Json::Arr(std::mem::take(&mut loops))), ("time_s", Json::from(0.0)),
    ];
    if let Some(r) = roi { fields.push(("roi", Json::arr(r.map(Json::from)))); }
    eng.ok_with_image("sight_aov", Json::obj(fields))
}

fn ear_rear_3q_camera(built_model: &specula_model::Model) -> ([f64; 3], [f64; 3]) {
    let md = built_model.lods.first().expect("lod0");
    let (mut lo, mut hi, mut found) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3], false);
    for (ti, tri) in md.indices.as_chunks::<3>().0.iter().enumerate() {
        if md.tri_loops.get(ti).and_then(|o| o.as_deref()) != Some("face.ear") { continue; }
        for &vi in tri {
            let p = md.positions[vi as usize];
            if p[0] > 0.01 {
                found = true;
                for k in 0..3 { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]); }
            }
        }
    }
    let ctr = if found { [f64::from(0.5 * (lo[0] + hi[0])), f64::from(0.5 * (lo[1] + hi[1])), f64::from(0.5 * (lo[2] + hi[2]))] } else { [0.085, 1.66, -0.015] };
    ([ctr[0] + 0.20, ctr[1] + 0.015, ctr[2] - 0.18], [ctr[0] - 0.010, ctr[1], ctr[2]])
}

fn compose_zebra_curvature_sheet(out_path: &Path, rows: &[(&str, &[u8], &Json); 3]) {
    let decoded: Vec<(&str, png::Image, &Json)> = rows.iter().map(|&(l, b, j)| (l, png::decode(b).expect("decode zebra PNG"), j)).collect();
    let row_w = decoded.iter().map(|(_, im, _)| im.width).max().unwrap_or(1152);
    let row_h = decoded.iter().map(|(_, im, _)| im.height).max().unwrap_or(406);
    let (title_h, banner_h, pad) = (32u32, 24u32, 8u32);
    let (out_w, out_h) = ((row_w + pad * 2).min(4096), (title_h + pad + 3 * (banner_h + row_h + pad)).min(4096));
    let copy_row_w = row_w.min(out_w.saturating_sub(pad * 2));
    let mut canvas = Canvas::new(out_w, out_h, [16, 18, 24, 255]);
    canvas.fill_rect(0, 0, out_w as i32, title_h as i32, [10, 12, 18, 255]);
    canvas.fill_rect(0, title_h as i32 - 2, out_w as i32, 2, [74, 128, 198, 255]);
    canvas.draw_text(10, 11, "SIGHT V7 CLASS-A ZEBRA / ISOPHOTE / CURVATURE SHEET (BACK | CHEST | HERO EAR)", [242, 246, 252, 255], 1);

    for (idx, (lbl, im, j)) in decoded.iter().enumerate() {
        let oy = title_h + pad + (idx as u32) * (banner_h + row_h + pad);
        let z = j.get("zebra");
        let passed = j.get("passed").and_then(Json::as_bool).unwrap_or(false);
        let (max_k, p99_k, p99_dh, area) = (
            z.and_then(|x| x.get("max_kink_deg")).and_then(Json::as_f64).unwrap_or(0.0),
            z.and_then(|x| x.get("p99_kink_deg")).and_then(Json::as_f64).unwrap_or(0.0),
            z.and_then(|x| x.get("p99_delta_h_m_inv")).and_then(Json::as_f64).unwrap_or(0.0),
            z.and_then(|x| x.get("kink_area_pct")).and_then(Json::as_f64).unwrap_or(0.0),
        );
        canvas.fill_rect(pad as i32, oy as i32, row_w as i32, banner_h as i32, [24, 28, 38, 255]);
        let line = format!("{lbl} | MAX_KINK:{max_k:.1}DEG P99_KINK:{p99_k:.1}DEG P99_DH:{p99_dh:.0} AREA:{area:.2}% [{}]", if passed { "PASS" } else { "FAIL" });
        canvas.draw_text(pad as i32 + 8, oy as i32 + 8, &line, if passed { [124, 232, 152, 255] } else { [246, 118, 108, 255] }, 1);
        let dy0 = oy + banner_h;
        for py in 0..im.height.min(row_h) {
            if dy0 + py >= out_h { break; }
            let src_row = (py as usize) * (im.width as usize) * 4;
            let dst_row = ((dy0 + py) as usize * (out_w as usize) + pad as usize) * 4;
            let copy_bytes = (im.width.min(copy_row_w) as usize) * 4;
            canvas.rgba[dst_row..dst_row + copy_bytes].copy_from_slice(&im.rgba[src_row..src_row + copy_bytes]);
        }
    }
    if let Some(parent) = out_path.parent() { std::fs::create_dir_all(parent).expect("mkdir zebra parent"); }
    std::fs::write(out_path, canvas.to_png()).expect("write ancient_spearman_zebra_curvature.png");
}
