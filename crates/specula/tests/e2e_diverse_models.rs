#![cfg(feature = "agent")]
#![forbid(unsafe_code)]

//! Hot E2E 1 & Hot E2E 2 — Diverse-Model Verification & Side-by-Side Comparison Suite (`<= 480` LOC).
//!
//! 1. [`hot_e2e_1_diverse_humans_vs_ancient_spearman`]: verifies "Artemis" (26yo petite female
//!    huntress, 24 mm bow grip) & "Borin" (52yo broad elder blacksmith, 32 mm hammer grip) vs
//!    Ancient Spearman across ALL Sight Next CPU & Live-Vulkan sensors, `stage_cache`, and renders
//!    `artemis_sheet.png`, `borin_sheet.png`, `human_triad_compare.png`, and `hot_e2e_1_report.json`.
//! 2. [`hot_e2e_2_nonhuman_creature_prop_and_sight_math_vs_spearman`]: verifies "Kaelen" (quadruped
//!    stalker `body_plan` + fur/mane `pilus` + jaw) & "Aegis" (multi-material bronze shield-lantern
//!    halberd) vs Ancient Spearman across Sight Next universal math, `SightScorecard`, deterministic
//!    `model_fit`, 3-axis SO(3) + uniform scale invariance, Live-Vulkan `specular_craft_multi`,
//!    `kaelen_creature.png`, `aegis_prop.png`, and `hot_e2e_2_report.json`.

#[allow(dead_code)]
#[path = "part11b_captures/sheet.rs"]
mod sheet;
#[allow(dead_code)]
#[path = "support/e2e_diverse_harness.rs"]
mod harness;
#[allow(dead_code)]
#[path = "support/e2e_diverse_recipes.rs"]
mod recipes;

use std::collections::BTreeMap;

use harness::{
    build_with_fresh_cache_bench, call_ok, capture_image, capture_rgba, connect_agent,
    eval_hand_proportions_posed, extract_contact_parts, gpu_validation_count, j, out_dir,
    pose_fury, pose_grip_r, rasterize_masks, rn32, rn64, run_vk_specular_multi, spawn_server,
    transform_se3_scale, v3, GPU_LOCK,
};
use recipes::{
    aegis_recipe, artemis_bow_recipe, artemis_recipe, borin_hammer_recipe, borin_recipe,
    build_gripped_prop_contact_pair, grip_pole_recipe, human_specs, kaelen_recipe, spearman_recipe,
    DIVERSE_STYLE, GRAZING_RIM_ENV, JAW_SNARL_AUS, STUDIO_KEY_ENV,
};
use sheet::{save_contact_sheet, Tile};
use specula::sight_fit_engine::{
    run_model_fit, FitKnobSpec, ModelFitInput, COMPACT_FIT_MAX_BYTES, DEFAULT_LAMBDA_REG,
    DEFAULT_MAX_EVALS, DEFAULT_MAX_WORK_UNITS,
};
use specula_anim::math::qrot;
use specula_anim::Skeleton;
use specula_asset_ir::{AssetIR, SkinWeightsIR};
use specula_core::Json;
use specula_model::{build_with_cache, math3, BuildParams, StageCache, Style};
use specula_sight::geom::resolve_socket_world;
use specula_sight::{
    analyze_polyline_taper, analyze_rigged_chain_taper, audit_contact_graph,
    audit_corneal_catchlight_v8, audit_dihedral_fairness, audit_ear_morphology,
    audit_eyelid_cornea_geo, audit_foot_proportions, audit_forehead_brow_fury,
    audit_hair_card_planks, audit_hand_craft_ext, audit_hand_grip, audit_oral_depth_and_tongue,
    audit_relief_floor, audit_seam_cone, measure_oral_3d_geometry, validate_two_sided,
    ContactGraphConfig, CornealCatchlightConfig, CylinderHandle, DihedralFairnessConfig,
    ExpectedContactRule, EyelidCorneaGeoConfig, FairnessMode, FootProportionsConfig,
    HairCardPlankConfig, HandCraftExtConfig, OralDepthTongueConfig, ScorecardProfile,
    SeamConeOptions, SeamExpectation, SightScorecard, SpecRule, SpecRuleKind, SpecSheetV1,
    SpecularCraftConfig, TaperBounds, EXEMPT_CREASE_LOOPS, GROUND_PART_NAME,
};

fn lm_map(ir: &AssetIR) -> BTreeMap<String, [f32; 3]> {
    ir.sockets.iter().map(|s| (s.name.clone(), resolve_socket_world(ir, s).0)).collect()
}

struct CpuHumanRow { id: String, json: Json, ir: AssetIR, rest: Vec<[f32; 3]>, fury: Vec<[f32; 3]>, flare_mm: f32, lms: BTreeMap<String, [f32; 3]>, failing_subgates: Vec<String> }

#[test]
fn hot_e2e_1_diverse_humans_vs_ancient_spearman() {
    let style = Style::parse(DIVERSE_STYLE).expect("style");
    let specs = human_specs();
    let mut cpu_rows: Vec<CpuHumanRow> = Vec::new();
    let mut all_subgate_failures: Vec<String> = Vec::new();
    let mut md_rows: Vec<String> = Vec::new();

    for sp in &specs {
        let (built, skel, ir, hash, xor, cold_ms, warm_ms, cache_bytes, cache_hits) =
            build_with_fresh_cache_bench(sp.recipe_src, &style);
        assert_eq!(xor, 0, "{}: cold vs warm stage_cache hash mismatch", sp.id);
        assert!(cache_hits >= 4, "{}: expected stage_cache hits >= 4, got {cache_hits}", sp.id);
        assert!(cache_bytes <= 128 * 1024 * 1024, "{}: stage_cache exceeded 128 MB ({cache_bytes})", sp.id);

        let lib = built.extras.blendshapes.as_ref();
        let rest = ir.geometry.positions.clone();
        let mut rest_mb = Vec::with_capacity(skel.len());
        skel.model_space(&skel.rest_pose(), &mut rest_mb);
        let (fury_pos, _) = pose_fury(&ir, lib, &skel, sp.expr_aus);
        let grip_tgt = [-0.24 * (sp.stature_m as f32 / 1.80), 1.02 * (sp.stature_m as f32 / 1.80), 0.30];
        let (grip_pos, grip_mb) = pose_grip_r(&ir, lib, &skel, &built.extras.landmarks, sp.grip_radius_m, grip_tgt);

        let rel = audit_relief_floor(&ir, &rest, &sp.rel_cfg);
        let foot_l = audit_foot_proportions(&ir, &rest, &FootProportionsConfig { side: "l".into(), ..Default::default() });
        let foot_r = audit_foot_proportions(&ir, &rest, &FootProportionsConfig { side: "r".into(), ..Default::default() });
        let hp_l = eval_hand_proportions_posed(sp.id, &ir, &rest, &skel, &rest_mb, "l", false);
        let hp_r = eval_hand_proportions_posed(sp.id, &ir, &rest, &skel, &rest_mb, "r", false);
        let hp_g = eval_hand_proportions_posed(sp.id, &ir, &grip_pos, &skel, &grip_mb, "r", true);
        let hc_l = audit_hand_craft_ext(&ir, &rest, &rest, &HandCraftExtConfig { side: "l".into(), is_gripped: false, ..Default::default() });
        let hc_r = audit_hand_craft_ext(&ir, &rest, &rest, &HandCraftExtConfig { side: "r".into(), is_gripped: false, ..Default::default() });
        let hc_g = audit_hand_craft_ext(&ir, &rest, &grip_pos, &HandCraftExtConfig { side: "r".into(), is_gripped: true, ..Default::default() });
        let grip_cyl = CylinderHandle { axis_origin: grip_tgt, axis_dir: [0.0, 1.0, 0.0], radius_m: sp.grip_radius_m, half_len_m: 0.14 };
        let hg_prop = audit_hand_grip(&ir, &rest, &grip_pos, "r", Some(grip_cyl));
        let grip_pair = build_gripped_prop_contact_pair(sp.id, &ir, &grip_pos, &style, grip_tgt, sp.grip_radius_m);
        let grip_cg = audit_contact_graph(&grip_pair, &ContactGraphConfig {
            proximity_band_mm: 6.0, contact_threshold_mm: 2.0,
            expected_contacts: vec![ExpectedContactRule { part_a: "hand_r_skin".into(), part_b: "gripped_prop".into(), min_contact_pct: 25.0, max_gap_mm: 2.5, max_pen_mm: 0.5, max_support_tilt_deg: None }],
            ..Default::default()
        });
        let grip_prop_ok = hg_prop.passed_anatomical_hand_gate && hg_prop.max_prop_penetration_mm <= 0.5 && hg_prop.digits.iter().all(|d| d.prop_min_gap_mm <= 2.0) && grip_cg.passed;
        let g1 = audit_forehead_brow_fury(&ir, &rest, Some(&fury_pos), &sp.g1_cfg);
        let g2 = audit_eyelid_cornea_geo(&ir, &rest, &EyelidCorneaGeoConfig::default());
        let g4 = audit_ear_morphology(&ir, &rest, &sp.g4_cfg);
        let (throat_mm, tongue_mm, flare_mm) = measure_oral_3d_geometry(&ir, &fury_pos);
        let g3_cpu_ok = throat_mm >= 40.0 && tongue_mm >= 18.0 && flare_mm <= 7.5;
        let hair = audit_hair_card_planks(&ir, &rest, &HairCardPlankConfig::sight_next_volumetric());

        // Strict truthful roll-up: EVERY sub-gate on EVERY human counts toward `passed` (zero bypasses!).
        let mut model_fails: Vec<String> = Vec::new();
        for (gate, ok, info) in [
            ("relief_floor", rel.passed, format!("{:?}", rel.failures)),
            ("foot_l", foot_l.passed, format!("{:?}", foot_l.failures)),
            ("foot_r", foot_r.passed, format!("{:?}", foot_r.failures)),
            ("hand_prop_rest_l", hp_l.passed, format!("{:?}", hp_l.failures)),
            ("hand_prop_rest_r", hp_r.passed, format!("{:?}", hp_r.failures)),
            ("hand_prop_grip_r", hp_g.passed, format!("{:?}", hp_g.failures)),
            ("hand_craft_rest_l", hc_l.passed, format!("{:?}", hc_l.failures)),
            ("hand_craft_rest_r", hc_r.passed, format!("{:?}", hc_r.failures)),
            ("hand_craft_grip_r", hc_g.passed, format!("{:?}", hc_g.failures)),
            ("hand_grip_prop_surface_r", grip_prop_ok, format!("contact={:.1}% pen={:.2}mm cg={:?}", hg_prop.overall_prop_contact_pct, hg_prop.max_prop_penetration_mm, grip_cg.failures)),
            ("g1_forehead_brow_fury", g1.passed, format!("{:?}", g1.failures)),
            ("g2_eyelid_cornea_geo", g2.passed, format!("{:?}", g2.failures)),
            ("g4_ear_morphology", g4.passed, format!("{:?}", g4.failures)),
            ("g3_oral_cpu", g3_cpu_ok, format!("th={throat_mm:.2} tg={tongue_mm:.2} fl={flare_mm:.2}")),
            ("g7_hair_planks", hair.passed, format!("{:?}", hair.failures)),
        ] {
            if !ok {
                let msg = format!("{}.{gate}: {info}", sp.id);
                model_fails.push(msg.clone());
                all_subgate_failures.push(msg);
            }
        }
        let speedup = cold_ms / warm_ms.max(0.01);
        let lms = lm_map(&ir);
        let row_json = Json::obj([
            ("model", Json::from(sp.id)), ("sex", Json::from(if sp.is_female { "female" } else { "male" })),
            ("stature_m", Json::from(sp.stature_m)), ("muscle", Json::from(rn32(sp.muscle))),
            ("grip_diameter_mm", Json::from(rn32(sp.grip_radius_m * 2000.0))),
            ("hash", Json::from(format!("{hash:016x}"))),
            ("stage_cache", Json::obj([
                ("bit_identical", Json::Bool(xor == 0)), ("cold_ms", Json::from(rn64(cold_ms))),
                ("warm_ms", Json::from(rn64(warm_ms))), ("speedup_x", Json::from(rn64(speedup))),
                ("hits", Json::from(cache_hits)), ("bytes_used", Json::from(cache_bytes as u64)),
            ])),
            ("relief_floor", rel.to_json()),
            ("foot_l", foot_l.to_json()), ("foot_r", foot_r.to_json()),
            ("hand_prop_rest_l", hp_l.to_json()), ("hand_prop_rest_r", hp_r.to_json()), ("hand_prop_grip_r", hp_g.to_json()),
            ("hand_craft_rest_l", hc_l.to_json()), ("hand_craft_rest_r", hc_r.to_json()), ("hand_craft_grip_r", hc_g.to_json()),
            ("hand_grip_prop_r", hg_prop.to_json()), ("hand_prop_contact_graph_r", grip_cg.to_json()),
            ("g1_forehead_brow_fury", g1.to_json()), ("g2_eyelid_cornea_geo", g2.to_json()), ("g4_ear_morphology", g4.to_json()),
            ("g3_oral_cpu", Json::obj([("passed", Json::Bool(g3_cpu_ok)), ("throat_mm", Json::from(rn32(throat_mm))), ("tongue_mm", Json::from(rn32(tongue_mm))), ("lip_flare_mm", Json::from(rn32(flare_mm)))])),
            ("g7_hair_planks", hair.to_json()),
        ]);
        md_rows.push(format!(
            "| {} | {:.2}m {} | {:.1}x ({:.0}->{:.0}ms) | {} (pec {:.1}/spn {:.1}) | {} (arch {:.1}) | {} ({:.0}mm ext {:.1}° c {:.0}%/p {:.2}) | {} (drop {:.1}/tilt {:.1}°) | {} (apex {:.2}) | {} ({:.1}x{:.1}) | {} (th {:.1}/fl {:.2}) | {} (n={} loft {:.1}) |",
            sp.id, sp.stature_m, if sp.is_female { "F" } else { "M" }, speedup, cold_ms, warm_ms,
            if rel.passed { "PASS" } else { "FAIL" }, rel.pec_belly_proj_mm, rel.spinal_furrow_depth_mm,
            if foot_l.passed && foot_r.passed { "PASS" } else { "FAIL" }, foot_l.medial_arch_clearance_mm,
            if hp_l.passed && hp_r.passed && hp_g.passed && hc_l.passed && hc_r.passed && hc_g.passed && grip_prop_ok { "PASS" } else { "FAIL" }, sp.grip_radius_m * 2000.0, hc_g.gripped_wrist_ext_deg, hg_prop.overall_prop_contact_pct, hg_prop.max_prop_penetration_mm,
            if g1.passed { "PASS" } else { "FAIL" }, g1.fury_medial_brow_drop_mm, g1.fury_brow_v_tilt_deg,
            if g2.passed { "PASS" } else { "FAIL" }, g2.cornea_dome_apex_mm,
            if g4.passed { "PASS" } else { "FAIL" }, g4.ear_height_mm, g4.ear_width_mm,
            if g3_cpu_ok { "PASS" } else { "FAIL" }, throat_mm, flare_mm,
            if hair.passed { "PASS" } else { "FAIL" }, hair.card_count, hair.p90_tip_loft_mm,
        ));
        cpu_rows.push(CpuHumanRow { id: sp.id.to_owned(), json: row_json, ir, rest, fury: fury_pos, flare_mm, lms, failing_subgates: model_fails });
    }

    let out = out_dir();
    let mut vk_rows: BTreeMap<String, Json> = BTreeMap::new();
    let mut sheet_paths: Vec<String> = Vec::new();
    let mut gpu_val_total = 0u64;

    if specula_gpu::is_available() {
        let _g = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let bow_prop = artemis_bow_recipe();
        let hammer_prop = borin_hammer_recipe();
        let spear_pole = grip_pole_recipe("spear_pole", 0.0175, 1.04, "ash_wood");
        let srv = spawn_server("hot1", DIVERSE_STYLE, &[
            ("artemis.json", artemis_recipe()), ("borin.json", borin_recipe()), ("spearman.json", spearman_recipe()),
            ("bow_riser.json", &bow_prop), ("hammer_haft.json", &hammer_prop), ("spear_pole.json", &spear_pole),
        ]);
        let mut c = connect_agent(srv.port, "hot_e2e_1");
        call_ok(&mut c, "world_env", j(STUDIO_KEY_ENV));
        for r in ["recipes/artemis.json", "recipes/borin.json", "recipes/spearman.json", "recipes/bow_riser.json", "recipes/hammer_haft.json", "recipes/spear_pole.json"] {
            call_ok(&mut c, "model_build", Json::obj([("recipe", Json::from(r))]));
        }
        let mut triad_full: Vec<Tile> = Vec::new();
        let mut triad_expr: Vec<Tile> = Vec::new();
        let poles = [("bow_riser", "recipes/bow_riser.json"), ("hammer_haft", "recipes/hammer_haft.json"), ("spear_pole", "recipes/spear_pole.json")];

        for (idx, sp) in specs.iter().enumerate() {
            let x_off = idx as f64 * 8.0;
            let ent = format!("/{}", sp.id);
            let pole_ent = format!("/{}", poles[idx].0);
            call_ok(&mut c, "world_spawn", Json::obj([("name", Json::from(sp.id)), ("shape", Json::from("model")), ("recipe", Json::from(format!("recipes/{}", sp.recipe_file))), ("position", v3([x_off, 0.0, 0.0]))]));
            call_ok(&mut c, "world_spawn", Json::obj([("name", Json::from(poles[idx].0)), ("shape", Json::from("model")), ("recipe", Json::from(poles[idx].1)), ("position", v3([x_off - 0.28, 0.0, 0.30]))]));

            let row = &mut cpu_rows[idx];
            let (ir, rest, fury_pos, flare_mm, lms) = (&row.ir, &row.rest, &row.fury, row.flare_mm, &row.lms);
            let head_y = sp.stature_m * 0.915;
            let stom = lms.get("head.mouth.stomion").copied().unwrap_or([0.0, (head_y - 0.05) as f32, 0.085]);
            let eye_l = lms.get("head.eye_l.pupil").copied().unwrap_or([0.031, head_y as f32, 0.082]);

            // Live-Vulkan showcase captures (Rest Front / 3-4 / Profile / Feet)
            call_ok(&mut c, "world_env", j(STUDIO_KEY_ENV));
            let t_front = capture_image(&mut c, [x_off, sp.stature_m * 0.52, 2.55], [x_off, sp.stature_m * 0.50, 0.0], 42.0, 384, 512, None);
            let t_34 = capture_image(&mut c, [x_off + 1.05, sp.stature_m * 0.56, 2.25], [x_off, sp.stature_m * 0.50, 0.0], 42.0, 384, 512, None);
            let t_prof = capture_image(&mut c, [x_off + 2.35, sp.stature_m * 0.54, 0.05], [x_off, sp.stature_m * 0.50, 0.0], 42.0, 384, 512, None);
            let t_feet = capture_image(&mut c, [x_off + 0.38, 0.28, 0.88], [x_off, 0.06, 0.04], 36.0, 384, 512, None);

            // Live-Vulkan G7 Specular Craft (key + grazing rim)
            let sc = run_vk_specular_multi(&mut c, ir, rest, x_off, [0.14, f64::from(eye_l[1]) + 0.04, 0.65], [0.0, f64::from(eye_l[1]), 0.04], 25.0, 320, 320, STUDIO_KEY_ENV, GRAZING_RIM_ENV, &SpecularCraftConfig { require_skin: true, require_hair: true, ..Default::default() });
            if !sc.passed { let msg = format!("{}.vk_specular: {:?}", sp.id, sc.failures); row.failing_subgates.push(msg.clone()); all_subgate_failures.push(msg); }

            // Live-Vulkan G2-opt Corneal Catchlight
            call_ok(&mut c, "world_env", j(STUDIO_KEY_ENV));
            let ((ew, eh), e_eye, e_tgt, e_fov) = ((256u32, 256u32), [f64::from(eye_l[0]) + 0.008, f64::from(eye_l[1]) + 0.002, f64::from(eye_l[2]) + 0.16], [f64::from(eye_l[0]), f64::from(eye_l[1]), f64::from(eye_l[2])], 22.0);
            let (e_dids, e_depth, _, e_cls) = rasterize_masks(ir, rest, e_eye, e_tgt, e_fov, ew, eh);
            let eye_ids: Vec<u32> = e_cls.iter().filter_map(|(&d, &cl)| cl.is_eye_or_cornea().then_some(d)).collect();
            let (ee_w, et_w) = ([x_off + e_eye[0], e_eye[1], e_eye[2]], [x_off + e_tgt[0], e_tgt[1], e_tgt[2]]);
            let (e_pbr, e_alb, e_spc) = (capture_rgba(&mut c, ee_w, et_w, e_fov, ew, eh, None), capture_rgba(&mut c, ee_w, et_w, e_fov, ew, eh, Some("albedo")), capture_rgba(&mut c, ee_w, et_w, e_fov, ew, eh, Some("specular")));
            let c8 = audit_corneal_catchlight_v8(ew, eh, &e_pbr, &e_alb, Some(&e_spc), &e_dids, &e_depth, &CornealCatchlightConfig::sight_next(eye_ids));
            if !c8.passed { let msg = format!("{}.vk_catchlight: {:?}", sp.id, c8.failures); row.failing_subgates.push(msg.clone()); all_subgate_failures.push(msg); }

            // Live-Vulkan Grip + Expression Showcase & G3 Oral Depth/Tongue
            call_ok(&mut c, "anim_interact", Json::obj([("path", Json::from(ent.as_str())), ("kind", Json::from("grip")), ("hand", Json::from("right")), ("target_entity", Json::from(pole_ent.as_str())), ("target_landmark", Json::from("grip.handle")), ("grip_kind", Json::from("power")), ("grip_radius_m", Json::from(f64::from(sp.grip_radius_m))), ("thumb_oppose", Json::Bool(true))]));
            let t_grip = capture_image(&mut c, [x_off - 0.56, sp.stature_m * 0.62, 0.68], [x_off - 0.22, sp.stature_m * 0.58, 0.24], 32.0, 384, 512, None);
            call_ok(&mut c, "anim_expression", Json::obj([("path", Json::from(ent.as_str())), ("preset", Json::from("angry")), ("intensity", Json::from(1.0)), ("asymmetry", Json::from(0.0)), ("micro_life", Json::Bool(false)), ("blend_s", Json::from(0.0)), ("au_overrides", j(sp.expr_aus_json))]));
            let t_shout = capture_image(&mut c, [x_off + 0.14, f64::from(eye_l[1]) - 0.01, 0.54], [x_off, f64::from(eye_l[1]) - 0.02, 0.03], 28.0, 384, 512, None);

            let ((mw, mh), m_eye, m_tgt, m_fov) = ((320u32, 320u32), [f64::from(stom[0]), f64::from(stom[1]) - 0.014, f64::from(stom[2]) + 0.23], [f64::from(stom[0]), f64::from(stom[1]) - 0.012, f64::from(stom[2]) - 0.04], 22.0);
            let (m_dids, m_depth, m_inv, m_cls) = rasterize_masks(ir, fury_pos, m_eye, m_tgt, m_fov, mw, mh);
            let (me_w, mt_w) = ([x_off + m_eye[0], m_eye[1], m_eye[2]], [x_off + m_tgt[0], m_tgt[1], m_tgt[2]]);
            let (m_pbr, m_nrm, m_orm) = (capture_rgba(&mut c, me_w, mt_w, m_fov, mw, mh, None), capture_rgba(&mut c, me_w, mt_w, m_fov, mw, mh, Some("normals")), capture_rgba(&mut c, me_w, mt_w, m_fov, mw, mh, Some("orm")));
            let o_cfg = OralDepthTongueConfig { teeth_ids: m_cls.iter().filter_map(|(&d, &cl)| cl.is_teeth().then_some(d)).collect(), tongue_ids: m_cls.iter().filter_map(|(&d, &cl)| cl.is_mouth_tongue().then_some(d)).collect(), oral_cavity_ids: m_cls.iter().filter_map(|(&d, &cl)| cl.is_oral_cavity().then_some(d)).collect(), expr_lip_flare_over_teeth_mm: Some(flare_mm), ..Default::default() };
            let g3 = audit_oral_depth_and_tongue(mw, mh, &m_pbr, &m_nrm, &m_orm, &m_dids, &m_depth, &m_inv, &o_cfg);
            if !g3.passed { let msg = format!("{}.vk_oral: {:?}", sp.id, g3.failures); row.failing_subgates.push(msg.clone()); all_subgate_failures.push(msg); }

            if sp.id == "artemis" || sp.id == "borin" {
                let p = out.join(format!("{}_sheet.png", sp.id));
                let tiles = vec![
                    Tile { label: "01 FRONT".into(), image: t_front },
                    Tile { label: "02 3/4 HERO".into(), image: t_34.clone() },
                    Tile { label: "03 PROFILE".into(), image: t_prof },
                    Tile { label: "04 FURY / SHOUT".into(), image: t_shout.clone() },
                    Tile { label: format!("05 {}", sp.grip_label), image: t_grip },
                    Tile { label: "06 BARE FEET (G6)".into(), image: t_feet },
                ];
                save_contact_sheet(&p, sp.title, 3, &tiles).expect("save human sheet");
                sheet_paths.push(p.display().to_string());
            }
            triad_full.push(Tile { label: format!("{} 3/4 ({:.2}M)", sp.id.to_ascii_uppercase(), sp.stature_m), image: t_34 });
            triad_expr.push(Tile { label: format!("{} FURY ({})", sp.id.to_ascii_uppercase(), if g3.passed && c8.passed && sc.passed { "VK PASS" } else { "VK CHECK" }), image: t_shout });
            vk_rows.insert(sp.id.to_owned(), Json::obj([("g7_specular_craft", sc.to_json()), ("g2_catchlight_v8", c8.to_json()), ("g3_oral_depth_tongue", g3.to_json())]));
        }
        let triad_path = out.join("human_triad_compare.png");
        let mut triad_tiles = triad_full;
        triad_tiles.extend(triad_expr);
        save_contact_sheet(&triad_path, "HOT E2E 1 SIDE-BY-SIDE TRIAD: ARTEMIS | BORIN | ANCIENT SPEARMAN", 3, &triad_tiles).expect("save triad");
        sheet_paths.push(triad_path.display().to_string());
        gpu_val_total = gpu_validation_count(&mut c);
        if gpu_val_total != 0 { all_subgate_failures.push(format!("gpu.validation == {gpu_val_total}")); }
        c.close();
    }

    let mut all_humans_passed = gpu_val_total == 0 && all_subgate_failures.is_empty();
    let models_json: Vec<Json> = cpu_rows.into_iter().map(|mut row| {
        if let Some(vk) = vk_rows.remove(&row.id) { row.json.set("live_vulkan", vk); }
        let m_ok = row.failing_subgates.is_empty();
        all_humans_passed &= m_ok;
        row.json.set("model_passed", Json::Bool(m_ok));
        row.json.set("failing_subgates", Json::arr(row.failing_subgates.iter().map(|s| Json::from(s.as_str()))));
        row.json
    }).collect();
    let report = Json::obj([
        ("suite", Json::from("hot_e2e_1_diverse_humans_vs_ancient_spearman")),
        ("gpu_validation_errors", Json::from(gpu_val_total)),
        ("sheets", Json::arr(sheet_paths.iter().map(|s| Json::from(s.as_str())))),
        ("models", Json::Arr(models_json)),
        ("all_humans_passed", Json::Bool(all_humans_passed)),
        ("passed", Json::Bool(all_humans_passed)),
        ("subgate_failures", Json::arr(all_subgate_failures.iter().map(|s| Json::from(s.as_str())))),
        ("failures", Json::arr(all_subgate_failures.iter().map(|s| Json::from(s.as_str())))),
    ]);
    let report_path = out.join("hot_e2e_1_report.json");
    std::fs::write(&report_path, report.to_pretty()).expect("write hot_e2e_1_report.json");
    println!("\n=== HOT E2E 1 COMPARISON TABLE (vs Ancient Spearman) ===");
    println!("| Model | Build | Cache | Relief | G6 Feet | G5 Grip | G1 Brow/Fury | G2 Eye | G4 Ear | G3 Oral CPU | G7 Hair |");
    println!("|---|---|---|---|---|---|---|---|---|---|---|");
    for r in &md_rows { println!("{r}"); }
    println!("Report: {} | Sheets: {:?} | all_humans_passed={all_humans_passed} | gpu.validation={gpu_val_total}", report_path.display(), sheet_paths);
    assert!(all_humans_passed, "Hot E2E 1 subgate failures:\n{}", all_subgate_failures.join("\n"));
}

#[test]
fn hot_e2e_2_nonhuman_creature_prop_and_sight_math_vs_spearman() {
    let style = Style::parse(DIVERSE_STYLE).expect("style");
    let cache = StageCache::with_defaults();
    let bp = BuildParams::new(&style);
    let mut kaelen_fails: Vec<String> = Vec::new();
    let mut aegis_fails: Vec<String> = Vec::new();
    let mut spear_fails: Vec<String> = Vec::new();
    let mut inv_fails: Vec<String> = Vec::new();

    // 1. Build Kaelen (Quadruped Stalker), Aegis (Seated Hero Prop), and Ancient Spearman baseline.
    let kaelen_m = build_with_cache(kaelen_recipe(), &bp, &cache).expect("build kaelen");
    let kaelen_sk = Skeleton::from_rig(kaelen_m.rig.as_ref().expect("kaelen rig")).expect("kaelen skel");
    let kaelen_ir = AssetIR::from_specula_model(&kaelen_m, Some(&kaelen_sk)).expect("kaelen ir");
    let aegis_seated_src = aegis_recipe(0.94, 0.42, 0.036);
    let aegis_m = build_with_cache(&aegis_seated_src, &bp, &cache).expect("build aegis");
    let aegis_ir = AssetIR::from_specula_model(&aegis_m, None).expect("aegis ir");
    let spear_m = build_with_cache(spearman_recipe(), &bp, &cache).expect("build spearman");
    let spear_sk = Skeleton::from_rig(spear_m.rig.as_ref().expect("spearman rig")).expect("spearman skel");
    let spear_ir = AssetIR::from_specula_model(&spear_m, Some(&spear_sk)).expect("spearman ir");

    // 2. Dihedral fairness across all 3 domains.
    let spear_skin_sm = spear_ir.geometry.submeshes.iter().find(|sm| sm.name.starts_with("skin_warrior")).map(|sm| sm.name.clone()).unwrap_or_else(|| "skin_warrior".into());
    let k_dih = audit_dihedral_fairness(&kaelen_ir, &kaelen_ir.geometry.positions, None, &DihedralFairnessConfig { mode: FairnessMode::Organic, max_p95_dihedral_deg: 28.0, max_sharp_edge_ratio: 0.08, ..Default::default() });
    let a_dih = audit_dihedral_fairness(&aegis_ir, &aegis_ir.geometry.positions, None, &DihedralFairnessConfig { mode: FairnessMode::HardSurface, crease_angle_deg: 30.0, max_p95_dihedral_deg: 22.0, max_sharp_edge_ratio: 0.05, ..Default::default() });
    let s_dih = audit_dihedral_fairness(&spear_ir, &spear_ir.geometry.positions, None, &DihedralFairnessConfig { mode: FairnessMode::Organic, loop_filter: Some("face.forehead".into()), exempt_crease_loops: EXEMPT_CREASE_LOOPS.iter().map(|&s| s.to_owned()).collect(), ..Default::default() });
    if !k_dih.passed { kaelen_fails.push(format!("kaelen.dihedral: {:?}", k_dih.failures)); }
    if !(a_dih.passed && a_dih.authored_crease_edge_count > 0) { aegis_fails.push(format!("aegis.dihedral: {:?}", a_dih.failures)); }
    if !s_dih.passed { spear_fails.push(format!("spearman.dihedral_forehead: {:?}", s_dih.failures)); }

    // 3. Contact-graph grounding & inter-part contacts.
    let k_parts = extract_contact_parts(&kaelen_ir, &kaelen_ir.geometry.positions, &kaelen_ir.geometry.normals);
    let k_min_y = k_parts.iter().find(|p| p.name == "stalker_hide").map(|p| p.positions.iter().map(|v| v[1]).fold(f32::INFINITY, f32::min)).unwrap_or(0.0);
    let k_cg = audit_contact_graph(&k_parts, &ContactGraphConfig { ground_y: Some(k_min_y), expected_contacts: vec![ExpectedContactRule { part_a: "stalker_hide".into(), part_b: GROUND_PART_NAME.into(), min_contact_pct: 1.0, max_gap_mm: 9.0, max_pen_mm: 2.0, max_support_tilt_deg: None }], ..Default::default() });
    let a_parts = extract_contact_parts(&aegis_ir, &aegis_ir.geometry.positions, &aegis_ir.geometry.normals);
    let a_cg = audit_contact_graph(&a_parts, &ContactGraphConfig {
        ground_y: Some(0.0),
        expected_contacts: vec![
            ExpectedContactRule { part_a: "bronze_base".into(), part_b: GROUND_PART_NAME.into(), min_contact_pct: 5.0, max_gap_mm: 2.0, max_pen_mm: 1.5, max_support_tilt_deg: None },
            ExpectedContactRule { part_a: "leather_grip".into(), part_b: "bronze_guard".into(), min_contact_pct: 5.0, max_gap_mm: 2.5, max_pen_mm: 2.0, max_support_tilt_deg: None },
        ], ..Default::default()
    });
    let s_parts = extract_contact_parts(&spear_ir, &spear_ir.geometry.positions, &spear_ir.geometry.normals);
    let s_cg = audit_contact_graph(&s_parts, &ContactGraphConfig { ground_y: Some(0.0), expected_contacts: vec![ExpectedContactRule { part_a: spear_skin_sm.clone(), part_b: GROUND_PART_NAME.into(), min_contact_pct: 1.0, max_gap_mm: 3.0, max_pen_mm: 2.0, max_support_tilt_deg: None }], ..Default::default() });
    if !(k_cg.passed && k_min_y.abs() < 0.02) { kaelen_fails.push(format!("kaelen.contact (k_min_y={:.2}mm): {:?}", k_min_y * 1000.0, k_cg.failures)); }
    if !a_cg.passed { aegis_fails.push(format!("aegis.contact: {:?}", a_cg.failures)); }
    if !s_cg.passed { spear_fails.push(format!("spearman.contact: {:?}", s_cg.failures)); }

    // 4. Taper profiles: Kaelen tail chain, Aegis tapered finial polyline, Spearman middle finger.
    let (k_sj, k_sw) = match kaelen_ir.geometry.skin.as_ref().expect("kaelen skin") {
        SkinWeightsIR::Four { joints, weights } => (joints.as_slice(), weights.as_slice()),
        _ => panic!("expected 4-bone skin"),
    };
    let (tb, tt) = (kaelen_sk.find("tail_base").expect("tail_base"), kaelen_sk.find("tail_tip").expect("tail_tip"));
    let k_taper = analyze_rigged_chain_taper("kaelen_tail", &kaelen_ir.geometry.positions, &kaelen_ir.geometry.indices, k_sj, k_sw, &[tb as u16, tt as u16], &[kaelen_sk.heads[tb], kaelen_sk.heads[tt], kaelen_sk.tails[tt]], 10, 0.14, &TaperBounds { min_taper_ratio: 1.05, max_taper_ratio: 5.0, max_bulbous_tip_ratio: 1.15, max_monotonicity_violations: 4 });
    let a_taper = analyze_polyline_taper("aegis_finial", &aegis_ir.geometry.positions, &aegis_ir.geometry.indices, &[[0.0, 1.34, 0.0], [0.0, 1.72, 0.0]], 10, 0.10, &TaperBounds { min_taper_ratio: 1.30, max_taper_ratio: 8.0, max_bulbous_tip_ratio: 0.95, max_monotonicity_violations: 2 });
    let (s_sj, s_sw) = match spear_ir.geometry.skin.as_ref().expect("spearman skin") {
        SkinWeightsIR::Four { joints, weights } => (joints.as_slice(), weights.as_slice()),
        _ => panic!("expected 4-bone skin"),
    };
    let sm_ids = ["middle_1_l", "middle_2_l", "middle_3_l"].map(|n| spear_sk.find(n).expect(n));
    let s_taper = analyze_rigged_chain_taper("spearman_mid_l", &spear_ir.geometry.positions, &spear_ir.geometry.indices, s_sj, s_sw, &sm_ids.map(|i| i as u16), &[spear_sk.heads[sm_ids[0]], spear_sk.heads[sm_ids[1]], spear_sk.heads[sm_ids[2]], spear_sk.tails[sm_ids[2]]], 10, 0.022, &TaperBounds::default());
    if !k_taper.passed { kaelen_fails.push(format!("kaelen.taper: {:?}", k_taper.failures)); }
    if !a_taper.passed { aegis_fails.push(format!("aegis.taper: {:?}", a_taper.failures)); }
    if !s_taper.passed { spear_fails.push(format!("spearman.taper: {:?}", s_taper.failures)); }

    // 5. Seam Cone (OBB SeamBasis + localized SightHotspots) on Aegis flush haft<->leather collar (seated & gapped), Kaelen paw<->claws, & Spearman brow<->skin.
    let seam_opts = SeamConeOptions { tile_size: 320, min_px_per_mm: 0.25, seam_normal: Some([0.0, 0.0, 1.0]), ..Default::default() };
    let a_seam = audit_seam_cone(&aegis_ir, &aegis_ir.geometry.positions, &SeamExpectation::ContactBand { part_a: "leather_grip".into(), part_b: "ash_wood".into(), max_gap_mm: 4.0, max_pen_mm: 2.0 }, &seam_opts);
    let basis_ortho = |b: specula_sight::SeamBasis| math3::dot(b.n, b.t).abs().max(math3::dot(b.n, b.b).abs()).max((math3::length(b.n) - 1.0).abs());
    let basis_ortho_err = basis_ortho(a_seam.basis);
    let mut a_gap_pos = aegis_ir.geometry.positions.clone();
    for sm in &aegis_ir.geometry.submeshes {
        if sm.name == "leather_grip" {
            let s = sm.first_index as usize;
            for &vi in &aegis_ir.geometry.indices[s..s + sm.index_count as usize] { a_gap_pos[vi as usize][1] += 0.012; }
        }
    }
    let a_seam_gap = audit_seam_cone(&aegis_ir, &a_gap_pos, &SeamExpectation::ContactBand { part_a: "leather_grip".into(), part_b: "ash_wood".into(), max_gap_mm: 4.0, max_pen_mm: 2.0 }, &seam_opts);
    let k_seam = audit_seam_cone(&kaelen_ir, &kaelen_ir.geometry.positions, &SeamExpectation::ContactBand { part_a: "stalker_fangs".into(), part_b: "stalker_hide".into(), max_gap_mm: 12.0, max_pen_mm: 15.0 }, &SeamConeOptions { tile_size: 160, min_px_per_mm: 0.4, seam_normal: Some([1.0, 0.0, 0.0]), zone_box: Some(([0.012, 0.775, 0.808], [0.028, 0.812, 0.826])), ..Default::default() });
    let spear_brow_sm = spear_ir.geometry.submeshes.iter().find(|sm| sm.name.contains("brows")).map(|sm| sm.name.clone()).unwrap_or_else(|| "linen_loincloth".into());
    let s_seam = audit_seam_cone(&spear_ir, &spear_ir.geometry.positions, &SeamExpectation::ContactBand { part_a: spear_brow_sm, part_b: spear_skin_sm.clone(), max_gap_mm: 12.0, max_pen_mm: 6.0 }, &SeamConeOptions { tile_size: 160, min_px_per_mm: 0.4, seam_normal: Some([0.0, 1.0, 0.0]), zone_box: Some(([-0.030, 1.685, 0.085], [0.030, 1.710, 0.115])), ..Default::default() });
    let a_seam_gap_neg_ok = !a_seam_gap.passed && !a_seam_gap.hotspots.is_empty();
    if !(a_seam.passed && basis_ortho_err < 1e-4 && a_seam_gap_neg_ok) {
        aegis_fails.push(format!("aegis.seam_cone: seated={}({:?}) ortho={basis_ortho_err:.5} gap_rej={} spots={}", a_seam.passed, a_seam.failure_reasons, !a_seam_gap.passed, a_seam_gap.hotspots.len()));
    }
    if !(k_seam.passed && basis_ortho(k_seam.basis) < 1e-4) { kaelen_fails.push(format!("kaelen.seam_cone: {:?} ortho={:.5}", k_seam.failure_reasons, basis_ortho(k_seam.basis))); }
    if !(s_seam.passed && basis_ortho(s_seam.basis) < 1e-4) { spear_fails.push(format!("spearman.seam_cone: {:?} ortho={:.5}", s_seam.failure_reasons, basis_ortho(s_seam.basis))); }

    // 6. SightScorecard across all 3 domain profiles + Anti-Goodhart two-sided validation.
    let k_sc = SightScorecard::for_profile(ScorecardProfile::CreatureFast).evaluate(&kaelen_ir, &kaelen_ir.geometry.positions);
    let a_sc_cfg = SightScorecard::for_profile(ScorecardProfile::HardSurfaceFast)
        .with_ground_y(0.0)
        .with_expected_contact(ExpectedContactRule { part_a: "leather_grip".into(), part_b: "bronze_guard".into(), min_contact_pct: 5.0, max_gap_mm: 2.5, max_pen_mm: 2.0, max_support_tilt_deg: None })
        .with_spec_sheet(SpecSheetV1 { name: "aegis_spec".into(), rules: vec![SpecRule { id: "guard_w".into(), label: "guard width".into(), kind: SpecRuleKind::AxisSpanMm { target: "part:bronze_guard".into(), axis: 0, target_mm: 420.0, tol_mm: 30.0 } }] });
    let a_sc = a_sc_cfg.evaluate(&aegis_ir, &aegis_ir.geometry.positions);
    let s_sc = SightScorecard::for_profile(ScorecardProfile::HumanBodyFast).with_muscle(0.95).evaluate(&spear_ir, &spear_ir.geometry.positions);
    if let Err(e) = validate_two_sided(&k_sc.gates) { kaelen_fails.push(format!("kaelen.scorecard two-sided: {e}")); }
    if !k_sc.passed { kaelen_fails.push(format!("kaelen.scorecard failed: worst={:.3}", k_sc.worst_margin)); }
    if let Err(e) = validate_two_sided(&a_sc.gates) { aegis_fails.push(format!("aegis.scorecard two-sided: {e}")); }
    if !a_sc.passed { aegis_fails.push(format!("aegis.scorecard failed: worst={:.3}", a_sc.worst_margin)); }
    if let Err(e) = validate_two_sided(&s_sc.gates) { spear_fails.push(format!("spearman.scorecard two-sided: {e}")); }
    if !s_sc.passed { spear_fails.push(format!("spearman.scorecard failed: worst={:.3}", s_sc.worst_margin)); }

    // 7. Deterministic bounded `model_fit` (<= 4 knobs, L2 reg, bit-identical across 2 runs, <= 1499 B).
    let misaligned_aegis = aegis_recipe(1.06, 0.30, 0.036);
    let run_fit = || run_model_fit(&ModelFitInput {
        recipe_json: &misaligned_aegis, style: &style, library: None, base_values: &[], seed: Some(11),
        params: vec![FitKnobSpec::new("guard_y", 0.80, 1.14, 1.06, 0.05), FitKnobSpec::new("guard_w", 0.26, 0.54, 0.30, 0.06)],
        scorecard: a_sc_cfg.clone(), max_evals: DEFAULT_MAX_EVALS, max_work_units: DEFAULT_MAX_WORK_UNITS,
        lambda_reg: DEFAULT_LAMBDA_REG, cache: Some(&StageCache::with_defaults()),
    }).expect("model_fit");
    let (fit1, fit2) = (run_fit(), run_fit());
    let fit_bit_eq = fit1.best_params.iter().zip(&fit2.best_params).all(|((k1, v1), (k2, v2))| k1 == k2 && v1.to_bits() == v2.to_bits())
        && fit1.after.worst_margin.to_bits() == fit2.after.worst_margin.to_bits();
    let fit_compact_len = fit1.to_compact_json().to_string().len();
    if !(!fit1.before.passed && fit1.feasible && fit1.after.passed && fit_bit_eq && fit_compact_len <= COMPACT_FIT_MAX_BYTES) {
        aegis_fails.push(format!("aegis.model_fit: before={} feasible={} bit_eq={fit_bit_eq} bytes={fit_compact_len} patch={:?}", fit1.before.passed, fit1.feasible, fit1.best_params));
    }

    // 8. 3-Axis SO(3) + Translation + Uniform Scale invariance on Kaelen & Aegis.
    let (euler, tr, sc_f) = ([37.0f32, -29.0, 53.0], [2.5f32, -1.3, 4.1], 1.75f32);
    let (k_tp, k_tn, _) = transform_se3_scale(&kaelen_ir.geometry.positions, &kaelen_ir.geometry.normals, euler, tr, sc_f);
    let (a_tp, a_tn, q_rot) = transform_se3_scale(&aegis_ir.geometry.positions, &aegis_ir.geometry.normals, euler, tr, sc_f);
    let k_dih_t = audit_dihedral_fairness(&kaelen_ir, &k_tp, Some(&k_tn), &DihedralFairnessConfig { mode: FairnessMode::Organic, max_p95_dihedral_deg: 28.0, max_sharp_edge_ratio: 0.08, ..Default::default() });
    let a_dih_t = audit_dihedral_fairness(&aegis_ir, &a_tp, Some(&a_tn), &DihedralFairnessConfig { mode: FairnessMode::HardSurface, crease_angle_deg: 30.0, max_p95_dihedral_deg: 22.0, max_sharp_edge_ratio: 0.05, ..Default::default() });
    let a_seam_t = audit_seam_cone(&aegis_ir, &a_tp, &SeamExpectation::ContactBand { part_a: "leather_grip".into(), part_b: "ash_wood".into(), max_gap_mm: 4.0 * sc_f, max_pen_mm: 2.0 * sc_f }, &SeamConeOptions { tile_size: 160, min_px_per_mm: 0.1, seam_normal: Some(qrot(q_rot, [0.0, 0.0, 1.0])), ..Default::default() });
    let a_taper_t = analyze_polyline_taper("aegis_finial_se3", &a_tp, &aegis_ir.geometry.indices, &[math3::add(math3::scale(qrot(q_rot, [0.0, 1.34, 0.0]), sc_f), tr), math3::add(math3::scale(qrot(q_rot, [0.0, 1.72, 0.0]), sc_f), tr)], 10, 0.10 * sc_f, &TaperBounds { min_taper_ratio: 1.30, max_taper_ratio: 8.0, max_bulbous_tip_ratio: 0.95, max_monotonicity_violations: 2 });
    let d_k_p95 = (k_dih.p95_dihedral_deg - k_dih_t.p95_dihedral_deg).abs();
    let d_a_p95 = (a_dih.p95_dihedral_deg - a_dih_t.p95_dihedral_deg).abs();
    let d_taper_rel = (a_taper.proximal_to_distal_taper_ratio - a_taper_t.proximal_to_distal_taper_ratio).abs() / a_taper.proximal_to_distal_taper_ratio.max(1e-4);
    let d_seam_gap = (a_seam.rim_gap_mm - a_seam_t.rim_gap_mm / sc_f).abs();
    if !(d_k_p95 < 0.05 && d_a_p95 < 0.05 && d_taper_rel < 0.02 && d_seam_gap < 0.25) {
        inv_fails.push(format!("se3_scale_inv: dk={d_k_p95:.4} da={d_a_p95:.4} dtap={d_taper_rel:.4} dseam={d_seam_gap:.4}"));
    }

    // 9. Live-Vulkan rendering & Specular Craft across Kaelen, Aegis, and Spearman.
    let out = out_dir();
    let (mut vk_spec_k, mut vk_spec_a, mut vk_spec_s) = (Json::Null, Json::Null, Json::Null);
    let mut gpu_val_total = 0u64;
    let mut sheets = Vec::new();
    if specula_gpu::is_available() {
        let _g = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let srv = spawn_server("hot2", DIVERSE_STYLE, &[("kaelen.json", kaelen_recipe()), ("aegis.json", &aegis_seated_src), ("spearman.json", spearman_recipe())]);
        let mut c = connect_agent(srv.port, "hot_e2e_2");
        call_ok(&mut c, "world_env", j(STUDIO_KEY_ENV));
        for r in ["recipes/kaelen.json", "recipes/aegis.json", "recipes/spearman.json"] { call_ok(&mut c, "model_build", Json::obj([("recipe", Json::from(r))])); }
        call_ok(&mut c, "world_spawn", j(r#"{"name":"kaelen","shape":"model","recipe":"recipes/kaelen.json","position":[0,0,0]}"#));
        call_ok(&mut c, "world_spawn", j(r#"{"name":"aegis","shape":"model","recipe":"recipes/aegis.json","position":[8,0,0]}"#));
        call_ok(&mut c, "world_spawn", j(r#"{"name":"spearman","shape":"model","recipe":"recipes/spearman.json","position":[16,0,0]}"#));

        // Kaelen 2x2 showcase (Side, 3/4, Articulated Jaw Snarl, Rear/Tail) + specular_craft_multi
        let k_side = capture_image(&mut c, [2.15, 0.62, 0.05], [0.0, 0.52, 0.02], 38.0, 448, 384, None);
        let k_34 = capture_image(&mut c, [1.35, 0.78, 1.55], [0.0, 0.54, 0.12], 38.0, 448, 384, None);
        let k_rear = capture_image(&mut c, [-1.20, 0.72, -1.65], [0.0, 0.48, -0.20], 38.0, 448, 384, None);
        let k_sc_vk = run_vk_specular_multi(&mut c, &kaelen_ir, &kaelen_ir.geometry.positions, 0.0, [0.95, 0.78, 1.25], [0.0, 0.60, 0.22], 36.0, 320, 320, STUDIO_KEY_ENV, GRAZING_RIM_ENV, &SpecularCraftConfig { require_skin: false, require_hair: true, ..Default::default() });
        if !k_sc_vk.passed { kaelen_fails.push(format!("kaelen.vk_specular: {:?}", k_sc_vk.failures)); }
        vk_spec_k = k_sc_vk.to_json();
        call_ok(&mut c, "world_env", j(STUDIO_KEY_ENV));
        call_ok(&mut c, "anim_expression", Json::obj([("path", Json::from("/kaelen")), ("preset", Json::from("angry")), ("intensity", Json::from(1.0)), ("asymmetry", Json::from(0.0)), ("micro_life", Json::Bool(false)), ("blend_s", Json::from(0.0)), ("au_overrides", j(JAW_SNARL_AUS))]));
        let k_jaw = capture_image(&mut c, [0.42, 0.83, 1.22], [0.0, 0.78, 0.72], 26.0, 448, 384, None);
        let kp = out.join("kaelen_creature.png");
        save_contact_sheet(&kp, "MODEL C: KAELEN PREDATORY STALKER (FANGS + CLAWS + DARK MANE + JAW)", 2, &[
            Tile { label: "01 SIDE PROFILE".into(), image: k_side }, Tile { label: "02 3/4 STALKER".into(), image: k_34 },
            Tile { label: "03 ARTICULATED JAW SNARL".into(), image: k_jaw }, Tile { label: "04 REAR / TAIL TAPER".into(), image: k_rear },
        ]).expect("save kaelen");
        sheets.push(kp.display().to_string());

        // Aegis 2x2 showcase + specular_craft_multi
        let a_front = capture_image(&mut c, [8.0, 0.94, 2.40], [8.0, 0.90, 0.0], 42.0, 448, 448, None);
        let a_34 = capture_image(&mut c, [9.18, 1.06, 1.98], [8.0, 0.90, 0.0], 42.0, 448, 448, None);
        let a_head = capture_image(&mut c, [8.38, 1.24, 1.16], [7.96, 1.17, 0.04], 38.0, 448, 448, None);
        let a_sc_vk = run_vk_specular_multi(&mut c, &aegis_ir, &aegis_ir.geometry.positions, 8.0, [0.85, 0.95, 1.65], [0.0, 0.88, 0.0], 40.0, 320, 320, STUDIO_KEY_ENV, GRAZING_RIM_ENV, &SpecularCraftConfig { require_skin: false, require_hair: false, ..Default::default() });
        let a_graz = capture_image(&mut c, [8.98, 1.04, 1.88], [8.0, 0.92, 0.0], 40.0, 448, 448, None);
        if !a_sc_vk.passed { aegis_fails.push(format!("aegis.vk_specular: {:?}", a_sc_vk.failures)); }
        vk_spec_a = a_sc_vk.to_json();
        let ap = out.join("aegis_prop.png");
        save_contact_sheet(&ap, "MODEL D: AEGIS WAR-HALBERD / ORNATE BRONZE SHIELD-LANTERN", 2, &[
            Tile { label: "01 FULL FRONT".into(), image: a_front }, Tile { label: "02 3/4 HERO".into(), image: a_34 },
            Tile { label: "03 LANTERN, BUCKLER & BLADE".into(), image: a_head }, Tile { label: "04 GRAZING RIM SPECULAR".into(), image: a_graz },
        ]).expect("save aegis");
        sheets.push(ap.display().to_string());

        // Spearman reference live-Vulkan specular_craft_multi
        let s_sc_vk = run_vk_specular_multi(&mut c, &spear_ir, &spear_ir.geometry.positions, 16.0, [0.14, 1.685, 0.65], [0.0, 1.645, 0.04], 25.0, 320, 320, STUDIO_KEY_ENV, GRAZING_RIM_ENV, &SpecularCraftConfig { require_skin: true, require_hair: true, ..Default::default() });
        if !s_sc_vk.passed { spear_fails.push(format!("spearman.vk_specular: {:?}", s_sc_vk.failures)); }
        vk_spec_s = s_sc_vk.to_json();
        gpu_val_total = gpu_validation_count(&mut c);
        if gpu_val_total != 0 { inv_fails.push(format!("gpu.validation == {gpu_val_total}")); }
        c.close();
    }

    let (kaelen_passed, aegis_passed, spearman_ref_passed, se3_passed) = (kaelen_fails.is_empty(), aegis_fails.is_empty(), spear_fails.is_empty(), inv_fails.is_empty());
    let mut subgate_failures = Vec::new();
    subgate_failures.extend(kaelen_fails.iter().cloned());
    subgate_failures.extend(aegis_fails.iter().cloned());
    subgate_failures.extend(spear_fails.iter().cloned());
    subgate_failures.extend(inv_fails.iter().cloned());
    let all_passed = kaelen_passed && aegis_passed && spearman_ref_passed && se3_passed && gpu_val_total == 0;
    let gap_neg_json = Json::obj([
        ("expected_reject", Json::Bool(true)), ("rejected_correctly", Json::Bool(!a_seam_gap.passed)),
        ("hotspots_emitted", Json::Bool(!a_seam_gap.hotspots.is_empty())), ("passed", Json::Bool(a_seam_gap_neg_ok)),
        ("raw_rim_gap_mm", Json::from(rn32(a_seam_gap.rim_gap_mm))),
    ]);
    let report = Json::obj([
        ("suite", Json::from("hot_e2e_2_nonhuman_creature_prop_and_sight_math_vs_spearman")),
        ("gpu_validation_errors", Json::from(gpu_val_total)),
        ("sheets", Json::arr(sheets.iter().map(|s| Json::from(s.as_str())))),
        ("kaelen_passed", Json::Bool(kaelen_passed)), ("aegis_passed", Json::Bool(aegis_passed)),
        ("spearman_ref_passed", Json::Bool(spearman_ref_passed)), ("se3_invariance_passed", Json::Bool(se3_passed)),
        ("kaelen", Json::obj([("passed", Json::Bool(kaelen_passed)), ("dihedral", k_dih.to_json()), ("contact_graph", k_cg.to_json()), ("taper", k_taper.to_json()), ("seam_cone", k_seam.to_json()), ("scorecard", k_sc.to_json()), ("vk_specular", vk_spec_k)])),
        ("aegis", Json::obj([("passed", Json::Bool(aegis_passed)), ("dihedral", a_dih.to_json()), ("contact_graph", a_cg.to_json()), ("taper", a_taper.to_json()), ("seam_cone_seated", a_seam.to_json()), ("seam_cone_gapped_negative_control", gap_neg_json), ("scorecard", a_sc.to_json()), ("model_fit", fit1.to_compact_json()), ("model_fit_bit_identical", Json::Bool(fit_bit_eq)), ("vk_specular", vk_spec_a)])),
        ("spearman_ref", Json::obj([("passed", Json::Bool(spearman_ref_passed)), ("dihedral", s_dih.to_json()), ("contact_graph", s_cg.to_json()), ("taper", s_taper.to_json()), ("seam_cone", s_seam.to_json()), ("scorecard", s_sc.to_json()), ("vk_specular", vk_spec_s)])),
        ("se3_scale_invariance", Json::obj([("passed", Json::Bool(se3_passed)), ("kaelen_p95_delta_deg", Json::from(rn32(d_k_p95))), ("aegis_p95_delta_deg", Json::from(rn32(d_a_p95))), ("aegis_taper_rel_delta", Json::from(rn32(d_taper_rel))), ("aegis_seam_gap_delta_mm", Json::from(rn32(d_seam_gap))), ("seam_basis_ortho_err", Json::from(rn32(basis_ortho_err)))])),
        ("passed", Json::Bool(all_passed)),
        ("subgate_failures", Json::arr(subgate_failures.iter().map(|s| Json::from(s.as_str())))),
        ("failures", Json::arr(subgate_failures.iter().map(|s| Json::from(s.as_str())))),
    ]);
    let rp = out.join("hot_e2e_2_report.json");
    std::fs::write(&rp, report.to_pretty()).expect("write hot_e2e_2_report.json");
    println!("\n=== HOT E2E 2 UNIVERSAL SIGHT MATH COMPARISON (Kaelen | Aegis | Ancient Spearman) ===");
    println!("| Model | Domain | Dihedral p95 | Contact | Taper Ratio | Seam Cone | Scorecard | SE(3)+Scale | model_fit |");
    println!("|---|---|---|---|---|---|---|---|---|");
    println!("| Kaelen | Creature | {:.2}° ({}) | {} | {:.2} ({}) | {} (gap {:.2}mm) | {} (m={:.2}) | dP95={:.4}° | N/A |", k_dih.p95_dihedral_deg, k_dih.passed, k_cg.passed, k_taper.proximal_to_distal_taper_ratio, k_taper.passed, k_seam.passed, k_seam.rim_gap_mm, k_sc.passed, k_sc.worst_margin, d_k_p95);
    println!("| Aegis | HardSurface | {:.2}° ({}) | {} | {:.2} ({}) | {} (gap {:.2}mm, rej={}) | {} (m={:.2}) | dP95={:.4}° dTap={:.4} | {} ({} evals, {}B) |", a_dih.p95_dihedral_deg, a_dih.passed, a_cg.passed, a_taper.proximal_to_distal_taper_ratio, a_taper.passed, a_seam.passed, a_seam.rim_gap_mm, !a_seam_gap.passed, a_sc.passed, a_sc.worst_margin, d_a_p95, d_taper_rel, fit1.feasible && fit_bit_eq, fit1.evals_used, fit_compact_len);
    println!("| Spearman | HumanBody | {:.2}° ({}) | {} | {:.2} ({}) | {} (gap {:.2}mm) | {} (m={:.2}) | ref | ref |", s_dih.p95_dihedral_deg, s_dih.passed, s_cg.passed, s_taper.proximal_to_distal_taper_ratio, s_taper.passed, s_seam.passed, s_seam.rim_gap_mm, s_sc.passed, s_sc.worst_margin);
    println!("Report: {} | Sheets: {:?} | passed={all_passed} (k={kaelen_passed} a={aegis_passed} s={spearman_ref_passed}) | gpu.validation={gpu_val_total}", rp.display(), sheets);
    assert!(all_passed, "Hot E2E 2 subgate failures:\n{}", subgate_failures.join("\n"));
}
