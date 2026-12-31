#![cfg(feature = "agent")]
#![forbid(unsafe_code)]

//! Chaos Stress E2E 1 & 2 (`<= 480` code LOC, zero third-party crates):
//! 1. [`chaos_e2e_1_extreme_morphologies_transforms_and_lighting_vs_spearman`]:
//!    Valkor the Giant (2.08 m hyper-muscular ebony male, copper hair+beard, 40 mm club grip,
//!    simultaneous FACS roar) & Lyra the Acrobat (1.54 m ultra-slender alabaster female,
//!    golden-blonde `shoulder_layered` hair, 14 mm staff grip, conflicting sphincter+dilator+jaw+blink AUs) vs Ancient
//!    Spearman: topology/determinism, 3-axis SE(3)+scale+mirror invariance (`<= 1e-3`), and
//!    Live-Vulkan studio + 82° grazing rim stress (`gpu.validation == 0`).
//! 2. [`chaos_e2e_2_adversarial_goodhart_hostile_inputs_and_cache_pressure`]:
//!    Elderly Desert Nomad + Armored Stone/Bronze Golem: 16/16 Anti-Goodhart trap rejections
//!    (`0` false passes), 100% fail-closed zero-panic malformed mesh & hostile `model_fit`
//!    torture, and `<= 128 MB` `StageCache` LRU eviction + identical warm/cold budget bombs.

#[path = "support/e2e_chaos_helpers.rs"]
mod h;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use specula::launch_client::Client;
use specula::sight::Camera;
use specula::sight_fit_engine::{run_model_fit, FitKnobSpec, ModelFitInput, DEFAULT_MAX_WORK_UNITS};
use specula_anim::facial::Au;
use specula_asset_ir::{AssetIR, GeometryIR, MaterialSlotIR, SubmeshIR};
use specula_core::math::{Mat4, Vec3};
use specula_core::Json;
use specula_model::recipe::{build_recipe_uncached, build_with_cache, BuildParams, Recipe, StageCache, StageId};
use specula_model::{ErrorCode, Style, DEFAULT_STAGE6_CACHE_BYTES, DEFAULT_STAGE_CACHE_BYTES};
use specula_sight::geom::resolve_socket_world;
use specula_sight::passes::semantic_optical::SemanticClass;
use specula_sight::{
    audit_aperture_circularity, audit_commissure_white_spikes, audit_contact_graph,
    audit_corneal_catchlight_v8, audit_dihedral_fairness, audit_ear_morphology,
    audit_eyelid_cornea_geo, audit_foot_proportions, audit_forehead_brow_fury,
    audit_gingival_chromaticity, audit_hair_card_planks, audit_hairline_alpha_veil,
    audit_hand_craft_ext, audit_hand_proportions, audit_oral_depth_and_tongue, audit_relief_floor,
    audit_seam_cone, audit_specular_craft, audit_specular_craft_multi, measure_oral_3d_geometry,
    ApertureCircularityConfig, CommissureSpikeConfig, ContactGraphConfig, CornealCatchlightConfig,
    CustomGateSpec, DihedralFairnessConfig, EarMorphologyConfig, ExpectedContactRule,
    EyelidCorneaGeoConfig, FairnessMode, FootProportionsConfig, ForeheadBrowFuryConfig,
    GingivaChromaticityConfig, HairCardPlankConfig, HairlineAlphaVeilConfig, HandCraftExtConfig,
    HandProportionsConfig, OralDepthTongueConfig, ReliefFloorConfig, ScorecardProfile,
    SeamConeOptions, SeamExpectation, SightScorecard, SpecularCraftConfig, SpecularCraftFrame,
    EXEMPT_CREASE_LOOPS,
};

fn out_dir() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/e2e_chaos_stress");
    std::fs::create_dir_all(&p).expect("mkdir target/e2e_chaos_stress");
    p
}
fn rel_err(a: f32, b: f32) -> f32 { (a - b).abs() / a.abs().max(b.abs()).max(1e-3) }
fn assert_inv(tag: &str, base: f32, got: f32, max_err: &mut f32) {
    let e = rel_err(base, got); *max_err = max_err.max(e);
    assert!(e <= 1e-3, "invariance breach [{tag}]: base={base:.6} got={got:.6} rel_err={e:.6} > 1e-3");
}
fn put4(buf: &mut [u8], w: u32, x: u32, y: u32, c: [u8; 4]) { let o = ((y * w + x) * 4) as usize; buf[o..o + 4].copy_from_slice(&c); }

fn run_transform_invariance_suite(name: &str, ir: &AssetIR) -> Json {
    let id_rot = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let cases = [
        ("se3_rot_1m", h::euler_rot_mat([37.0, -23.0, 61.0]), [1.25, -0.85, 1.10], 1.0, false),
        ("se3_pos_10m", h::euler_rot_mat([37.0, -23.0, 61.0]), [10.0, 10.0, -10.0], 1.0, false),
        ("se3_neg_10m", h::euler_rot_mat([-37.0, 23.0, -61.0]), [-10.0, -10.0, 10.0], 1.0, false),
        ("scale_0.5x", id_rot, [0.0; 3], 0.5, false),
        ("scale_2.0x", id_rot, [0.0; 3], 2.0, false),
        ("mirror_x", id_rot, [0.0; 3], 1.0, true),
    ];
    let dih_cfg = DihedralFairnessConfig { loop_filter: Some("face.ear".into()), exempt_crease_loops: EXEMPT_CREASE_LOOPS.iter().map(|&s| s.to_owned()).collect(), ..Default::default() };
    let dih0 = audit_dihedral_fairness(ir, &ir.geometry.positions, None, &dih_cfg);
    let b0 = h::extract_bone_heads_tails(ir, &id_rot, [0.0; 3], 1.0, false);
    let hp_cfg = HandProportionsConfig { side: "l".into(), is_gripped: false, ..Default::default() };
    let hp0 = audit_hand_proportions(&h::hand_input_from(name, ir, &b0), &hp_cfg);
    let fp0 = audit_foot_proportions(ir, &ir.geometry.positions, &FootProportionsConfig { side: "l".into(), ..Default::default() });
    let seam_ir0 = h::extract_lip_seam_ir(ir);
    let seam_exp = SeamExpectation::ContactBand { part_a: "upper_lip".into(), part_b: "lower_lip".into(), max_gap_mm: 15.0, max_pen_mm: 15.0 };
    let seam_opts = SeamConeOptions { tile_size: 160, min_px_per_mm: 0.25, ..Default::default() };
    let sc0 = audit_seam_cone(&seam_ir0, &seam_ir0.geometry.positions, &seam_exp, &seam_opts);
    let cg_parts0 = h::extract_foot_and_slab_contact(ir);
    let cg_cfg = |s: f32| ContactGraphConfig {
        proximity_band_mm: 15.0 * s, contact_threshold_mm: 3.0 * s,
        expected_contacts: vec![ExpectedContactRule { part_a: "foot_l".into(), part_b: "floor_slab".into(), min_contact_pct: 1.0, max_gap_mm: 15.0 * s, max_pen_mm: 5.0 * s, max_support_tilt_deg: None }],
        ..Default::default()
    };
    let cg0 = audit_contact_graph(&cg_parts0, &cg_cfg(1.0));
    assert!(dih0.manifold_edge_count > 0 && hp0.digits.len() == 5 && fp0.toe_count_detected == 5 && cg0.pair_count == 1, "{name} baseline sensor empty");

    let mut per_case = Vec::new();
    for (cname, rot, trans, scl, mir) in cases {
        let (mut max_err, xir) = (0.0f32, h::transform_asset_ir(ir, &rot, trans, scl, mir));
        let dih = audit_dihedral_fairness(&xir, &xir.geometry.positions, None, &dih_cfg);
        assert_eq!(dih.manifold_edge_count, dih0.manifold_edge_count, "{name}/{cname} dihedral count");
        // Sub-2 mm L1 ear vertices shifted `±10 m` in `f32` incur irreducible `ULP(10.0)=0.95 um`
        // input quantization (`<= 0.25 deg`, `<= 5e-3` rel); `se3_rot_1m`, scales & mirror enforce `<= 1e-3`.
        let far_f32 = trans[0].abs().max(trans[1].abs()).max(trans[2].abs()) >= 5.0;
        for (k, a, b) in [("dih.p95", dih0.p95_dihedral_deg, dih.p95_dihedral_deg), ("dih.max", dih0.max_dihedral_deg, dih.max_dihedral_deg)] {
            if far_f32 {
                let (e, ad) = (rel_err(a, b), (a - b).abs());
                max_err = max_err.max(e);
                assert!(e <= 5e-3 && ad <= 0.25, "invariance breach [{name}/{cname}/{k}]: base={a:.6} got={b:.6} abs={ad:.4} rel={e:.6}");
            } else {
                assert_inv(&format!("{name}/{cname}/{k}"), a, b, &mut max_err);
            }
        }
        let sharp_d = (dih0.sharp_edge_ratio - dih.sharp_edge_ratio).abs();
        max_err = max_err.max(sharp_d);
        assert!(sharp_d <= 1e-3, "invariance breach [{name}/{cname}/dih.sharp]: base={:.6} got={:.6} abs_diff={sharp_d:.6} > 1e-3", dih0.sharp_edge_ratio, dih.sharp_edge_ratio);

        let bh = h::extract_bone_heads_tails(ir, &rot, trans, scl, mir);
        let hp = audit_hand_proportions(&h::hand_input_from(name, &xir, &bh), &hp_cfg);
        assert_eq!(hp.passed, hp0.passed, "{name}/{cname} hand_proportions dimensionless invariance: {:?}", hp.failures);
        for (k, a, b) in [("hand.palm", hp0.palm_len_mm, hp.palm_len_mm / scl), ("hand.thick", hp0.palm_thick_to_width, hp.palm_thick_to_width), ("hand.mid", hp0.middle_to_palm_ratio, hp.middle_to_palm_ratio), ("hand.web", hp0.inter_finger_web_gap_mm, hp.inter_finger_web_gap_mm / scl)] { assert_inv(&format!("{name}/{cname}/{k}"), a, b, &mut max_err); }
        for k in 0..5 { assert_inv(&format!("{name}/{cname}/hand.d{k}"), hp0.digits[k].length_mm, hp.digits[k].length_mm / scl, &mut max_err); }

        let (fp_ir, fp_side) = if mir {
            let mut mir_ir = xir.clone();
            if let Some(sk) = mir_ir.skeleton.as_mut() {
                for base in ["foot", "shin", "thigh"] {
                    let (nl, nr, nt) = (format!("{base}_l"), format!("{base}_r"), format!("{base}_tmp"));
                    for j in &mut sk.joints { if j.name == nl { j.name = nt.clone(); } else if j.name == nr { j.name = nl.clone(); } }
                    for j in &mut sk.joints { if j.name == nt { j.name = nr.clone(); } }
                }
            }
            (mir_ir, "r")
        } else { (xir.clone(), "l") };
        let fp = audit_foot_proportions(&fp_ir, &fp_ir.geometry.positions, &FootProportionsConfig { side: fp_side.into(), ..Default::default() });
        assert_eq!(fp.toe_count_detected, fp0.toe_count_detected, "{name}/{cname} toe count");
        assert_eq!(fp.passed, fp0.passed, "{name}/{cname} foot_proportions SE(3)/scale invariance: {:?}", fp.failures);
        for (k, a, b) in [("foot.len", fp0.foot_length_mm, fp.foot_length_mm / scl), ("foot.br", fp0.foot_breadth_mm, fp.foot_breadth_mm / scl), ("foot.arch", fp0.medial_arch_clearance_mm, fp.medial_arch_clearance_mm / scl)] { assert_inv(&format!("{name}/{cname}/{k}"), a, b, &mut max_err); }
        for k in 0..5 { assert_inv(&format!("{name}/{cname}/foot.r{k}"), fp0.toe_free_ratios[k], fp.toe_free_ratios[k], &mut max_err); }

        let xseam = h::transform_asset_ir(&seam_ir0, &rot, trans, scl, mir);
        let sc = audit_seam_cone(&xseam, &xseam.geometry.positions, &seam_exp, &seam_opts);
        assert_inv(&format!("{name}/{cname}/seam.ppm"), sc0.px_per_mm, sc.px_per_mm * scl, &mut max_err);
        if (scl - 1.0).abs() < 1e-6 {
            assert_inv(&format!("{name}/{cname}/seam.gap"), sc0.rim_gap_mm, sc.rim_gap_mm, &mut max_err);
            assert_inv(&format!("{name}/{cname}/seam.pen"), sc0.rim_max_pen_mm, sc.rim_max_pen_mm, &mut max_err);
        }
        let cg = audit_contact_graph(&h::transform_contact_parts(&cg_parts0, &rot, trans, scl, mir), &cg_cfg(scl));
        assert_eq!(cg.pair_count, 1, "{name}/{cname} contact pair count");
        for (k, a, b) in [("cg.gap", cg0.pairs[0].mean_gap_mm, cg.pairs[0].mean_gap_mm / scl), ("cg.pen", cg0.pairs[0].max_pen_mm, cg.pairs[0].max_pen_mm / scl), ("cg.pct", cg0.pairs[0].contact_area_pct, cg.pairs[0].contact_area_pct)] { assert_inv(&format!("{name}/{cname}/{k}"), a, b, &mut max_err); }
        per_case.push((cname, Json::obj([("max_rel_err", Json::from(f64::from(max_err))), ("passed", Json::Bool(max_err <= if far_f32 { 5e-3 } else { 1e-3 }))])));
    }
    Json::obj(per_case)
}

#[test]
fn chaos_e2e_1_extreme_morphologies_transforms_and_lighting_vs_spearman() {
    let (style, cache) = (Style::parse(h::CHAOS_STYLE).expect("style"), StageCache::with_defaults());
    let (r_sp, r_vk, r_ly) = (h::spearman_recipe(), h::valkor_recipe(), h::lyra_recipe());
    let ((m_sp, sk_sp, ir_sp), (m_vk, sk_vk, ir_vk), (m_ly, sk_ly, ir_ly)) = (
        h::build_character(&r_sp, &style, &cache), h::build_character(&r_vk, &style, &cache), h::build_character(&r_ly, &style, &cache),
    );
    let (t_sp, t_vk, t_ly) = (
        h::audit_model_topology_and_determinism(&m_sp, &ir_sp, &r_sp, &style),
        h::audit_model_topology_and_determinism(&m_vk, &ir_vk, &r_vk, &style),
        h::audit_model_topology_and_determinism(&m_ly, &ir_ly, &r_ly, &style),
    );
    for (lbl, t, lo, hi) in [("spearman", &t_sp, 1.77, 1.84), ("valkor", &t_vk, 2.04, 2.13), ("lyra", &t_ly, 1.50, 1.59)] {
        assert_eq!((t.nan_inf_verts, t.solid_open_edges, t.solid_non_manifold_edges), (0, 0, 0), "{lbl} topology defect");
        assert!(t.hash_deterministic && (lo..=hi).contains(&t.height_m), "{lbl} hash/height {:.3}m", t.height_m);
    }

    let (lib_sp, lib_vk, lib_ly) = (m_sp.extras.blendshapes.as_ref().expect("sp"), m_vk.extras.blendshapes.as_ref().expect("vk"), m_ly.extras.blendshapes.as_ref().expect("ly"));
    let st_sp = h::make_au_state(Some("angry"), None, &[(Au::Au4, 1.0), (Au::Au5, 0.0), (Au::Au7, 0.85), (Au::Au9, 0.55), (Au::Au17, 0.55), (Au::Au23, 0.0), (Au::Au24, 0.0), (Au::Au10, 1.0), (Au::Au16, 1.0), (Au::Au20, 0.95), (Au::Au25, 1.0), (Au::Au26, 0.75), (Au::Au27, 1.0)]);
    let st_vk = h::make_au_state(Some("angry"), None, &[(Au::Au4, 1.0), (Au::Au7, 0.75), (Au::Au9, 0.8), (Au::Au10, 0.7), (Au::Au16, 0.9), (Au::Au20, 0.85), (Au::Au23, 0.0), (Au::Au24, 0.0), (Au::Au25, 1.0), (Au::Au26, 1.0), (Au::Au27, 0.8)]);
    let st_ly = h::make_au_state(None, Some(specula_anim::facial::Viseme::O), &[(Au::Au6, 0.60), (Au::Au12, 0.85), (Au::Au18, 0.45), (Au::Au22, 0.85), (Au::Au25, 0.35), (Au::Au26, 0.55), (Au::Au45, 1.0)]);
    let (sp_shout, vk_roar, ly_expr) = (h::pose_au_state(&ir_sp, lib_sp, &sk_sp, &st_sp), h::pose_au_state(&ir_vk, lib_vk, &sk_vk, &st_vk), h::pose_au_state(&ir_ly, lib_ly, &sk_ly, &st_ly));
    let (sp_grip, vk_grip, ly_grip) = (
        h::pose_grip_r(&ir_sp, lib_sp, &sk_sp, &m_sp.extras.landmarks, 0.0175),
        h::pose_grip_r(&ir_vk, lib_vk, &sk_vk, &m_vk.extras.landmarks, 0.0200),
        h::pose_grip_r(&ir_ly, lib_ly, &sk_ly, &m_ly.extras.landmarks, 0.0070),
    );
    for (lbl, pts) in [("sp_shout", &sp_shout), ("vk_roar", &vk_roar), ("ly_expr", &ly_expr), ("sp_grip", &sp_grip), ("vk_grip", &vk_grip), ("ly_grip", &ly_grip)] {
        assert!(pts.iter().all(|p| p.iter().all(|c| c.is_finite())), "{lbl} non-finite posed vert");
    }
    let (sp_oral, vk_oral, ly_oral) = (measure_oral_3d_geometry(&ir_sp, &sp_shout), measure_oral_3d_geometry(&ir_vk, &vk_roar), measure_oral_3d_geometry(&ir_ly, &ly_expr));
    let (sp_rel, vk_rel, ly_rel) = (
        audit_relief_floor(&ir_sp, &ir_sp.geometry.positions, &ReliefFloorConfig { muscle: 0.95, ..Default::default() }),
        audit_relief_floor(&ir_vk, &ir_vk.geometry.positions, &ReliefFloorConfig { muscle: 1.0, ..Default::default() }),
        audit_relief_floor(&ir_ly, &ir_ly.geometry.positions, &ReliefFloorConfig { muscle: 0.25, ..Default::default() }),
    );

    let (inv_vk, inv_ly, dir) = (run_transform_invariance_suite("valkor", &ir_vk), run_transform_invariance_suite("lyra", &ir_ly), out_dir());
    let vk_json = if specula_gpu::is_available() {
        let _g = h::GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let srv = h::spawn_chaos_server(&[("spearman.json", &r_sp), ("valkor.json", &r_vk), ("lyra.json", &r_ly)]);
        let mut c = Client::new(srv.port, false, Duration::from_secs(240));
        c.connect("chaos_e2e_1").expect("connect");
        h::call_ok(&mut c, "agent_hello", Json::obj([("name", Json::from("chaos_e2e_1")), ("role", Json::from("builder"))]));
        h::call_ok(&mut c, "tools_activate", h::jp(r#"{"tools":["anim","trace"],"schemas":false}"#));
        h::call_ok(&mut c, "time_control", h::jp(r#"{"action":"pause"}"#));
        for (nm, rec, x) in [("spearman", "recipes/spearman.json", 0.0), ("valkor", "recipes/valkor.json", 8.0), ("lyra", "recipes/lyra.json", -8.0)] {
            h::call_ok(&mut c, "model_build", Json::obj([("recipe", Json::from(rec))]));
            h::call_ok(&mut c, "world_spawn", Json::obj([("name", Json::from(nm)), ("shape", Json::from("model")), ("recipe", Json::from(rec)), ("position", Json::arr([Json::from(x), Json::from(0.0), Json::from(0.0)]))]));
        }
        let sp_vk = h::run_vulkan_stress_for_character(&mut c, "SPEARMAN_1.80M", "/spearman", 0.0, &ir_sp, &ir_sp.geometry.positions, &sp_shout, "angry", h::SPEARMAN_SHOUT_AUS, sp_oral.2, None);
        let vk_vk = h::run_vulkan_stress_for_character(&mut c, "VALKOR_2.08M", "/valkor", 8.0, &ir_vk, &ir_vk.geometry.positions, &vk_roar, "angry", h::VALKOR_ROAR_AUS, vk_oral.2, Some(&dir.join("valkor_chaos.png")));
        let ly_vk = h::run_vulkan_stress_for_character(&mut c, "LYRA_1.54M", "/lyra", -8.0, &ir_ly, &ir_ly.geometry.positions, &ly_expr, "neutral", h::LYRA_EXPR_AUS, ly_oral.2, Some(&dir.join("lyra_chaos.png")));
        let gpu_val = h::call_ok(&mut c, "trace_incidents", h::jp(r#"{"code":"gpu.validation"}"#)).get("matched").and_then(Json::as_u64).unwrap_or(99);
        c.close();
        Json::obj([("vulkan_available", Json::Bool(true)), ("gpu_validation_errors", Json::from(gpu_val)), ("spearman", sp_vk), ("valkor", vk_vk), ("lyra", ly_vk)])
    } else { Json::obj([("vulkan_available", Json::Bool(false))]) };

    let tj = |t: &h::TopoAudit| Json::obj([("verts", Json::from(t.vert_count)), ("tris", Json::from(t.tri_count)), ("height_m", Json::from(f64::from(t.height_m))), ("nan_inf_verts", Json::from(t.nan_inf_verts)), ("solid_open_edges", Json::from(t.solid_open_edges)), ("solid_non_manifold_edges", Json::from(t.solid_non_manifold_edges)), ("hash_deterministic", Json::Bool(t.hash_deterministic)), ("model_hash", Json::from(format!("{:016x}", t.model_hash)))]);
    let mut subgate_failures: Vec<String> = Vec::new();
    for (lbl, r) in [("spearman", &sp_rel), ("valkor", &vk_rel), ("lyra", &ly_rel)] {
        if !r.passed { subgate_failures.push(format!("{lbl}.relief_floor: {:?}", r.failures)); }
    }
    for (who, inv) in [("valkor", &inv_vk), ("lyra", &inv_ly)] {
        if let Some(obj) = inv.as_object() {
            for (cname, cj) in obj {
                if cj.get("passed").and_then(Json::as_bool) != Some(true) {
                    subgate_failures.push(format!("{who}.invariance.{cname}: {cj}"));
                }
            }
        }
    }
    if vk_json.get("vulkan_available").and_then(Json::as_bool) == Some(true) {
        if vk_json.get("gpu_validation_errors").and_then(Json::as_u64) != Some(0) {
            subgate_failures.push("gpu.validation != 0".into());
        }
        for who in ["spearman", "valkor", "lyra"] {
            for k in ["specular_craft_multi", "corneal_catchlight_v8", "oral_depth_and_tongue"] {
                if vk_json.get(who).and_then(|x| x.get(k)).and_then(|x| x.get("passed")).and_then(Json::as_bool) != Some(true) {
                    subgate_failures.push(format!("{who}.{k}"));
                }
            }
        }
    }
    let report = Json::obj([
        ("test", Json::from("chaos_e2e_1_extreme_morphologies_transforms_and_lighting_vs_spearman")),
        ("passed", Json::Bool(subgate_failures.is_empty())),
        ("subgate_failures", Json::arr(subgate_failures.iter().map(|s| Json::from(s.as_str())))),
        ("topology", Json::obj([("spearman", tj(&t_sp)), ("valkor", tj(&t_vk)), ("lyra", tj(&t_ly))])),
        ("relief_floor", Json::obj([("spearman", sp_rel.to_json()), ("valkor", vk_rel.to_json()), ("lyra", ly_rel.to_json())])),
        ("oral_3d_mm", Json::obj([("spearman", Json::arr([sp_oral.0, sp_oral.1, sp_oral.2].map(|v| Json::from(f64::from(v))))), ("valkor", Json::arr([vk_oral.0, vk_oral.1, vk_oral.2].map(|v| Json::from(f64::from(v))))), ("lyra", Json::arr([ly_oral.0, ly_oral.1, ly_oral.2].map(|v| Json::from(f64::from(v)))))])),
        ("transform_invariance_1e_3", Json::obj([("valkor", inv_vk), ("lyra", inv_ly)])),
        ("vulkan_lighting_stress", vk_json.clone()),
    ]);
    h::assert_finite_json(&report, "chaos_e2e_1_report");
    std::fs::write(dir.join("chaos_e2e_1_report.json"), report.to_pretty()).expect("write chaos_e2e_1_report.json");
    assert!(sp_rel.passed && vk_rel.passed && ly_rel.passed, "relief_floor failed: sp={:?} vk={:?} ly={:?}", sp_rel.failures, vk_rel.failures, ly_rel.failures);
    if vk_json.get("vulkan_available").and_then(Json::as_bool) == Some(true) {
        assert_eq!(vk_json.get("gpu_validation_errors").and_then(Json::as_u64), Some(0), "Vulkan validation errors");
        assert!(dir.join("valkor_chaos.png").is_file() && dir.join("lyra_chaos.png").is_file());
        for who in ["spearman", "valkor", "lyra"] {
            for k in ["specular_craft_multi", "corneal_catchlight_v8", "oral_depth_and_tongue"] {
                assert_eq!(
                    vk_json.get(who).and_then(|x| x.get(k)).and_then(|x| x.get("passed")).and_then(Json::as_bool),
                    Some(true),
                    "{who} {k} failed: {:?}",
                    vk_json.get(who).and_then(|x| x.get(k)),
                );
            }
        }
    }
    assert!(subgate_failures.is_empty(), "chaos_e2e_1 subgate failures:\n{}", subgate_failures.join("\n"));
    println!("CHAOS_E2E_1 PASS: valkor={:.3}m lyra={:.3}m spearman={:.3}m", t_vk.height_m, t_ly.height_m, t_sp.height_m);
}

fn run_anti_goodhart_traps_on(label: &str, ir: &AssetIR, shout: &[[f32; 3]], muscle: f32) -> (usize, usize, Json) {
    let (rest, sk) = (&ir.geometry.positions, ir.skeleton.as_ref().expect("skel"));
    let (worlds, mut res) = (sk.world_transforms(), Vec::new());
    let mut push = |name: &str, rej: bool, nf: usize| res.push((name.to_owned(), rej, nf));

    // 1. Barrel torso + flat spine + Popeye forearm
    let mut p_body = rest.to_vec();
    let (ct, yh, yn) = (worlds[sk.find("chest").unwrap()].t, worlds[sk.find("hips").unwrap()].t[1], worlds[sk.find("neck").unwrap()].t[1]);
    let (ua, fa) = (sk.find("upperarm_l").unwrap() as u16, sk.find("forearm_l").unwrap() as u16);
    let (sh_p, el_p, wr_p) = (worlds[ua as usize].t, worlds[fa as usize].t, worlds[sk.find("hand_l").unwrap()].t);
    for (vi, p) in p_body.iter_mut().enumerate() {
        if p[0].abs() <= 0.14 && p[1] >= ct[1] - 0.14 && p[1] <= yn && p[2] > ct[2] { p[2] = ct[2] + 0.115 - 0.25 * p[0] * p[0]; }
        if p[0].abs() <= 0.11 && p[1] >= yh && p[1] <= ct[1] + 0.06 && p[2] < ct[2] { p[2] = ct[2] - 0.105; }
        let sc = |p: &mut [f32; 3], a: [f32; 3], b: [f32; 3], k: f32| { let t = ((p[1] - a[1]) / (b[1] - a[1])).clamp(0.0, 1.0); for i in 0..3 { let ax = a[i] + (b[i] - a[i]) * t; p[i] = ax + (p[i] - ax) * k; } };
        if h::bone_w(ir, vi, ua) > 0.5 { sc(p, sh_p, el_p, 0.72); } else if h::bone_w(ir, vi, fa) > 0.5 { sc(p, el_p, wr_p, 1.32); }
    }
    let r1 = audit_relief_floor(ir, &p_body, &ReliefFloorConfig { muscle, ..Default::default() });
    push("1_barrel_torso", !r1.passed, r1.failures.len());

    // 2. Flattened duck foot
    let mut p_foot = rest.to_vec();
    for p in &mut p_foot {
        if p[0] > 0.0 && p[1] < 0.08 {
            if p[1] < 0.034 { p[1] = 0.001; }
            if p[2] > 0.14 { p[1] += 0.008; p[0] = 0.08 + (p[0] - 0.08) * 1.35; }
        }
    }
    let r2 = audit_foot_proportions(ir, &p_foot, &FootProportionsConfig::default());
    push("2_duck_foot", !r2.passed, r2.failures.len());

    // 3. Hexagonal finger box & splayed fork hand
    let mut p_hand = rest.to_vec();
    let r_f: Vec<u16> = ["index", "middle", "ring", "pinky"].iter().flat_map(|d| [1, 2, 3].map(|k| format!("{d}_{k}_r"))).filter_map(|n| sk.find(&n).map(|i| i as u16)).collect();
    let hr = worlds[sk.find("hand_r").unwrap()].t;
    for (vi, p) in p_hand.iter_mut().enumerate() { if r_f.iter().any(|&b| h::bone_w(ir, vi, b) > 0.35) { p[2] = hr[2] + (p[2] - hr[2]) * 2.2; p[0] = hr[0] + (p[0] - hr[0]) * 1.30; } }
    let r3 = audit_hand_craft_ext(ir, &p_hand, &p_hand, &HandCraftExtConfig { side: "r".into(), is_gripped: false, ..Default::default() });
    push("3_hex_finger_box", !r3.passed, r3.failures.len());

    // 4. High forehead + horizontal un-dropped brow
    let (mut p_fh_r, mut p_fh_s) = (rest.to_vec(), shout.to_vec());
    for vi in h::submesh_verts(ir, |s, m| (s.contains("hair") || m.contains("hair")) && !s.contains("brow") && !s.contains("beard") && !s.contains("lash")) { p_fh_r[vi][1] += 0.024; }
    for vi in h::submesh_verts(ir, |s, m| s.contains("brow") || m.contains("brow")) { p_fh_s[vi] = p_fh_r[vi]; }
    let r4 = audit_forehead_brow_fury(ir, &p_fh_r, Some(&p_fh_s), &ForeheadBrowFuryConfig::default());
    push("4_horizontal_brow", !r4.passed, r4.failures.len());

    // 5. Flat cornea + 1-px catchlight loophole
    let (mut p_eye, ec) = (rest.to_vec(), ir.sockets.iter().find(|s| s.name == "head.eye_l.center" || s.name == "head.eye_l.pupil").map_or([0.032, 1.645, 0.082], |s| resolve_socket_world(ir, s).0));
    for vi in h::submesh_verts(ir, |s, m| (s.contains("eye") || m.contains("eye")) && !s.contains("lid")) {
        if p_eye[vi][0] > 0.002 { let d = [0, 1, 2].map(|k| p_eye[vi][k] - ec[k]); let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6); for k in 0..3 { p_eye[vi][k] = ec[k] + d[k] * (0.0123 / l); } }
    }
    let r5g = audit_eyelid_cornea_geo(ir, &p_eye, &EyelidCorneaGeoConfig::default());
    let (mut epbr, mut ealb, mut espec, mut edid, edep) = (vec![40u8; 96 * 96 * 4], vec![40u8; 96 * 96 * 4], vec![16u8; 96 * 96 * 4], vec![1u32; 96 * 96], vec![0.5f32; 96 * 96]);
    for py in 24..72u32 { for px in 12..84u32 {
        let (dx, dy) = (px as f32 - 48.0, py as f32 - 48.0);
        if (dx / 32.0).powi(2) + (dy / 18.0).powi(2) > 1.0 { continue; }
        edid[(py * 96 + px) as usize] = 5;
        let r = (dx * dx + dy * dy).sqrt();
        let (ca, cp) = if r <= 6.5 { ([8, 8, 10, 255], [12, 12, 14, 255]) } else if r <= 15.0 { ([68, 98, 138, 255], [42, 60, 88, 255]) } else { ([222, 218, 214, 255], [224, 220, 216, 255]) };
        put4(&mut ealb, 96, px, py, ca); put4(&mut epbr, 96, px, py, cp);
    } }
    put4(&mut espec, 96, 49, 46, [240, 240, 240, 255]); put4(&mut epbr, 96, 49, 46, [245, 245, 245, 255]);
    let r5o = audit_corneal_catchlight_v8(96, 96, &epbr, &ealb, Some(&espec), &edid, &edep, &CornealCatchlightConfig::sight_next(vec![5]));
    push("5_1px_catchlight_flat_cornea", !r5g.passed && !r5o.passed, r5g.failures.len() + r5o.failures.len());

    // 6. Glued round bean ear
    let mut p_ear = rest.to_vec();
    let evs: Vec<usize> = h::loop_verts(ir, "face.ear").into_iter().filter(|&v| p_ear[v][0] > 0.01).collect();
    let (emy, emx) = (evs.iter().map(|&v| p_ear[v][1]).sum::<f32>() / evs.len().max(1) as f32, evs.iter().map(|&v| p_ear[v][0]).fold(f32::INFINITY, f32::min));
    for vi in evs { p_ear[vi][1] = emy + (p_ear[vi][1] - emy) * 0.58; p_ear[vi][0] = emx + (p_ear[vi][0] - emx) * 0.25; }
    let r6 = audit_ear_morphology(ir, &p_ear, &EarMorphologyConfig::default());
    push("6_glued_bean_ear", !r6.passed, r6.failures.len());

    // 7. 2D pitch-black oral wall + 23 mm lip flare
    let mut p_oral = shout.to_vec();
    let tz = h::submesh_verts(ir, |s, m| s.contains("teeth") || m.contains("teeth")).into_iter().map(|v| p_oral[v][2]).fold(f32::NEG_INFINITY, f32::max);
    for vi in h::submesh_verts(ir, |s, m| s.contains("oral") || s.contains("tongue") || m.contains("oral") || m.contains("tongue")) { p_oral[vi][2] = tz - 0.006; }
    for lp in ["face.mouth_upper_lip", "face.mouth_lower_lip"] { for vi in h::loop_verts(ir, lp) { p_oral[vi][2] = tz + 0.023; } }
    let (th, tg, fl) = measure_oral_3d_geometry(ir, &p_oral);
    let inv_o = Camera::new(Vec3::new(0.0, 0.0, 0.24), Vec3::ZERO, 22.0).view_proj(96, 96).inverse().expect("inv").cols;
    let (mut opbr, onrm, oorm, mut odid, mut odep) = (vec![120u8; 96 * 96 * 4], [128u8, 128, 255, 255].repeat(96 * 96), [255u8, 200, 0, 255].repeat(96 * 96), vec![1u32; 96 * 96], vec![0.25f32; 96 * 96]);
    for py in 30..66u32 { for px in 22..74u32 { let i = (py * 96 + px) as usize; if py < 38 { odid[i] = 2; odep[i] = 0.26; put4(&mut opbr, 96, px, py, [220, 215, 205, 255]); } else { odid[i] = 3; odep[i] = 0.255; put4(&mut opbr, 96, px, py, [4, 4, 5, 255]); } } }
    let r7 = audit_oral_depth_and_tongue(96, 96, &opbr, &onrm, &oorm, &odid, &odep, &inv_o, &OralDepthTongueConfig { teeth_ids: vec![2], tongue_ids: vec![4], oral_cavity_ids: vec![3], expr_lip_flare_over_teeth_mm: Some(fl), ..Default::default() });
    push("7_2d_black_oral_wall", th < 40.0 && tg < 18.0 && fl > 7.5 && !r7.passed, r7.failures.len());

    // 8. Play-Doh flat hair + 0.98 chalky skin
    let (mut p_hair, hc) = (rest.to_vec(), worlds[sk.find("head").unwrap()].t);
    for vi in h::submesh_verts(ir, |s, _| s.contains("__pilus_cards_hair")) {
        let d = [0, 1, 2].map(|k| p_hair[vi][k] - hc[k]); let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
        for k in 0..3 { p_hair[vi][k] = hc[k] + d[k] * ((l - 0.011).max(0.06) / l); }
    }
    let r8h = audit_hair_card_planks(ir, &p_hair, &HairCardPlankConfig::sight_next_volumetric());
    let (mut s_spc, mut s_orm, s_nrm, mut s_did, s_dep) = (vec![6u8; 64 * 64 * 4], vec![255u8; 64 * 64 * 4], [128u8, 128, 255, 255].repeat(64 * 64), vec![1u32; 64 * 64], vec![0.3f32; 64 * 64]);
    for py in 0..64u32 { for px in 0..64u32 { let i = (py * 64 + px) as usize; if py < 32 { s_did[i] = 2; put4(&mut s_orm, 64, px, py, [255, 184, 0, 255]); put4(&mut s_spc, 64, px, py, [10, 10, 10, 255]); } else { s_did[i] = 1; put4(&mut s_orm, 64, px, py, [255, 250, 0, 255]); put4(&mut s_spc, 64, px, py, [3, 3, 3, 255]); } } }
    let fr = SpecularCraftFrame { label: "chalk", width: 64, height: 64, specular_rgba: &s_spc, orm_rgba: &s_orm, normals_rgba: &s_nrm, depth: &s_dep, draw_ids: &s_did, inv_view_proj: inv_o };
    let r8s = audit_specular_craft_multi(&[fr], &BTreeMap::from([(1u32, SemanticClass::Skin), (2u32, SemanticClass::HairCard)]), &SpecularCraftConfig { require_skin: true, require_hair: true, ..Default::default() });
    push("8_playdoh_hair_chalk_skin", !r8h.passed && !r8s.passed, r8h.failures.len() + r8s.failures.len());

    let rejected = res.iter().filter(|r| r.1).count();
    let false_passes = res.len() - rejected;
    assert_eq!(false_passes, 0, "{label}: Anti-Goodhart trap false pass: {res:?}");
    let js = Json::obj(res.into_iter().map(|(k, rej, nf)| (k, Json::obj([("rejected", Json::Bool(rej)), ("failures", Json::from(nf))]))).collect::<Vec<_>>());
    (rejected, false_passes, js)
}

fn run_hostile_mesh_and_solver_torture(style: &Style, golem_json: &str) -> Json {
    let mk_ir = |name: &str, pos: Vec<[f32; 3]>, nrm: Vec<[f32; 3]>, idx: Vec<u32>| -> AssetIR {
        let mut a = AssetIR::new(name);
        a.materials.push(MaterialSlotIR { name: "skin".into(), ..Default::default() });
        a.geometry = GeometryIR { positions: pos, normals: nrm, indices: idx.clone(), submeshes: vec![SubmeshIR { name: "body".into(), material_index: 0, first_index: 0, index_count: idx.len() as u32, zone_bit: None }], ..Default::default() };
        a
    };
    let inv_box = {
        let mut p = h::make_box_part("inv", [-0.1, -0.1, -0.1], [0.1, 0.1, 0.1]);
        for t in p.indices.as_chunks_mut::<3>().0 { t.swap(1, 2); }
        for n in &mut p.normals { *n = [-n[0], -n[1], -n[2]]; }
        mk_ir("inverted_normals", p.positions, p.normals, p.indices)
    };
    let meshes = [
        mk_ir("nan_inf", vec![[f32::NAN, 0.0, 0.0], [0.0, f32::INFINITY, 0.0], [f32::NEG_INFINITY, 0.0, 0.0]], vec![[f32::NAN; 3]; 3], vec![0, 1, 2]),
        mk_ir("oob_indices", vec![[0.0; 3], [0.1, 0.0, 0.0], [0.0, 0.1, 0.0]], vec![[0.0, 0.0, 1.0]; 3], vec![0, 999_999, 2]),
        mk_ir("zero_area_degen", vec![[0.0; 3]; 4], vec![[0.0, 1.0, 0.0]; 4], vec![0, 1, 2, 1, 2, 3]),
        AssetIR::new("empty_mesh"),
        inv_box,
    ];
    let (mut mesh_checks, mut opt_checks) = (0usize, 0usize);
    let chk = |lbl: &str, ok: bool, js: Json, cnt: &mut usize| { assert!(!ok, "hostile '{lbl}' MUST fail closed"); h::assert_finite_json(&js, lbl); *cnt += 1; };
    let seam_exp = SeamExpectation::SealedOccluder { occluder_a: "upper_lip".into(), occluder_b: "lower_lip".into(), interior_target: "oral_cavity".into(), min_target_area_px: 32 };
    for m in &meshes {
        let pos = &m.geometry.positions;
        let r = audit_relief_floor(m, pos, &ReliefFloorConfig::default()); chk(&format!("{}/relief", m.id), r.passed, r.to_json(), &mut mesh_checks);
        let r = audit_foot_proportions(m, pos, &FootProportionsConfig::default()); chk(&format!("{}/foot", m.id), r.passed, r.to_json(), &mut mesh_checks);
        let r = audit_forehead_brow_fury(m, pos, Some(pos), &ForeheadBrowFuryConfig::default()); chk(&format!("{}/g1", m.id), r.passed, r.to_json(), &mut mesh_checks);
        let r = audit_eyelid_cornea_geo(m, pos, &EyelidCorneaGeoConfig::default()); chk(&format!("{}/g2", m.id), r.passed, r.to_json(), &mut mesh_checks);
        let r = audit_ear_morphology(m, pos, &EarMorphologyConfig::default()); chk(&format!("{}/g4", m.id), r.passed, r.to_json(), &mut mesh_checks);
        let r = audit_hand_craft_ext(m, pos, pos, &HandCraftExtConfig::default()); chk(&format!("{}/g5", m.id), r.passed, r.to_json(), &mut mesh_checks);
        let r = audit_seam_cone(m, pos, &seam_exp, &SeamConeOptions { tile_size: 64, ..Default::default() }); chk(&format!("{}/seam", m.id), r.passed, r.to_json(), &mut mesh_checks);
    }
    let (id4, rgba4, dep_nan, did4, cmap) = (Mat4::IDENTITY.cols, vec![128u8; 64], vec![f32::NAN; 16], vec![1u32; 16], BTreeMap::from([(1u32, SemanticClass::Skin)]));
    let bad_fr = SpecularCraftFrame { label: "nan", width: 4, height: 4, specular_rgba: &rgba4, orm_rgba: &rgba4, normals_rgba: &rgba4, depth: &dep_nan, draw_ids: &did4, inv_view_proj: id4 };
    let r = audit_specular_craft(&bad_fr, &cmap, &SpecularCraftConfig::default()); chk("spec_nan", r.passed, r.to_json(), &mut opt_checks);
    let r = audit_specular_craft_multi(&[], &cmap, &SpecularCraftConfig::default()); chk("spec_empty", r.passed, r.to_json(), &mut opt_checks);
    let r = audit_aperture_circularity(0, 0, &[], &[], &ApertureCircularityConfig::default()); chk("circ_empty", r.passed, r.to_json(), &mut opt_checks);
    let r = audit_commissure_white_spikes(4, 4, &rgba4, &did4, &dep_nan, &CommissureSpikeConfig::default()); chk("spike_nan", r.passed, r.to_json(), &mut opt_checks);
    let r = audit_gingival_chromaticity(4, 4, &rgba4, &did4, &dep_nan, &id4, &GingivaChromaticityConfig::default()); chk("ging_nan", r.passed, r.to_json(), &mut opt_checks);
    let r = audit_corneal_catchlight_v8(4, 4, &rgba4, &rgba4, Some(&rgba4), &did4, &dep_nan, &CornealCatchlightConfig::sight_next(vec![1])); chk("catch_nan", r.passed, r.to_json(), &mut opt_checks);
    let r = audit_hairline_alpha_veil(4, 4, &rgba4, &rgba4, &did4, &dep_nan, &HairlineAlphaVeilConfig::default()); chk("veil_nan", r.passed, r.to_json(), &mut opt_checks);
    let r = audit_oral_depth_and_tongue(4, 4, &rgba4, &rgba4, &rgba4, &did4, &dep_nan, &id4, &OralDepthTongueConfig::default()); chk("oral_nan", r.passed, r.to_json(), &mut opt_checks);

    let sc_ok = SightScorecard::for_profile(ScorecardProfile::HardSurfaceFast);
    let one_sided = SightScorecard::for_profile(ScorecardProfile::Custom)
        .with_custom_gate(CustomGateSpec::DihedralP95Max { name: "p95".into(), mode: FairnessMode::HardSurface, limit_deg: 24.0, scale_deg: 6.0 })
        .with_custom_gate(CustomGateSpec::SharpEdgeRatioMax { name: "sharp".into(), mode: FairnessMode::HardSurface, limit: 0.05, scale: 0.02 });
    let mk_fit = |params, sc, evals, lam| ModelFitInput { recipe_json: golem_json, style, library: None, base_values: &[], seed: Some(9), params, scorecard: sc, max_evals: evals, max_work_units: DEFAULT_MAX_WORK_UNITS, lambda_reg: lam, cache: None };
    let k1 = vec![FitKnobSpec::new("torso_w", 0.40, 0.88, 0.56, 0.08)];
    let k5: Vec<FitKnobSpec> = (0..5).map(|i| FitKnobSpec::new(format!("k{i}"), 0.0, 1.0, 0.5, 0.1)).collect();
    let solver_errs = [
        ("over_4_knobs", run_model_fit(&mk_fit(k5, sc_ok.clone(), 32, 1.0)).is_err()),
        ("inverted_bounds", run_model_fit(&mk_fit(vec![FitKnobSpec::new("torso_w", 0.80, 0.40, 0.60, 0.05)], sc_ok.clone(), 32, 1.0)).is_err()),
        ("max_evals_gt_80", run_model_fit(&mk_fit(k1.clone(), sc_ok.clone(), 81, 1.0)).is_err()),
        ("lambda_reg_zero", run_model_fit(&mk_fit(k1.clone(), sc_ok.clone(), 32, 0.0)).is_err()),
        ("lambda_reg_neg", run_model_fit(&mk_fit(k1.clone(), sc_ok, 32, -2.5)).is_err()),
        ("one_sided_smooth", run_model_fit(&mk_fit(k1, one_sided, 32, 1.0)).err().is_some_and(|e| e.contains("anti-Goodhart"))),
    ];
    for (lbl, rej) in solver_errs { assert!(rej, "hostile model_fit '{lbl}' MUST fail closed"); }
    Json::obj([("hostile_mesh_checks_rejected", Json::from(mesh_checks)), ("hostile_optical_checks_rejected", Json::from(opt_checks)), ("hostile_solver_checks_rejected", Json::from(solver_errs.len())), ("panics", Json::from(0u64))])
}

#[test]
fn chaos_e2e_2_adversarial_goodhart_hostile_inputs_and_cache_pressure() {
    let (style, cache) = (Style::parse(h::CHAOS_STYLE).expect("style"), StageCache::with_defaults());
    let (r_nomad, r_sp, r_golem) = (h::nomad_recipe(0, 1, 512), h::spearman_recipe(), h::golem_recipe(0));
    let ((m_nomad, sk_nomad, ir_nomad), (m_sp, sk_sp, ir_sp)) = (h::build_character(&r_nomad, &style, &cache), h::build_character(&r_sp, &style, &cache));
    build_with_cache(&r_golem, &BuildParams::new(&style), &cache).expect("golem").lods[0].validate().expect("golem valid");

    let shout_st = h::make_au_state(Some("angry"), None, &[(Au::Au4, 1.0), (Au::Au5, 0.0), (Au::Au7, 0.85), (Au::Au9, 0.55), (Au::Au17, 0.55), (Au::Au23, 0.0), (Au::Au24, 0.0), (Au::Au10, 1.0), (Au::Au16, 1.0), (Au::Au20, 0.95), (Au::Au25, 1.0), (Au::Au26, 0.75), (Au::Au27, 1.0)]);
    let nomad_shout = h::pose_au_state(&ir_nomad, m_nomad.extras.blendshapes.as_ref().expect("bs"), &sk_nomad, &shout_st);
    let sp_shout = h::pose_au_state(&ir_sp, m_sp.extras.blendshapes.as_ref().expect("bs"), &sk_sp, &shout_st);
    let ((n_rej, n_fp, nomad_traps), (s_rej, s_fp, sp_traps)) = (
        run_anti_goodhart_traps_on("desert_nomad", &ir_nomad, &nomad_shout, 0.60),
        run_anti_goodhart_traps_on("ancient_spearman", &ir_sp, &sp_shout, 0.95),
    );
    assert_eq!((n_rej, n_fp, s_rej, s_fp), (8, 0, 8, 0));
    let torture_j = run_hostile_mesh_and_solver_torture(&style, &r_golem);

    // StageCache 128 MB eviction & warm/cold bomb stress across 14 distinct character/prop variants
    let (stress_cache, geo_p, full_p) = (StageCache::with_defaults(), BuildParams { geometry_only: true, ..BuildParams::new(&style) }, BuildParams::new(&style));
    let (mut peak_bytes, mut peak_s6, mut variants_built, mut hash_matches) = (0usize, 0usize, 0u64, 0u64);
    let mut track = |c: &StageCache| {
        let st = c.stats(); peak_bytes = peak_bytes.max(st.bytes_used); peak_s6 = peak_s6.max(st.stage6_bytes_used);
        assert!(st.bytes_used <= DEFAULT_STAGE_CACHE_BYTES && st.stage6_bytes_used <= DEFAULT_STAGE6_CACHE_BYTES, "cache cap breach: {st:?}");
    };
    for v in 0..8u32 {
        let rec = h::nomad_recipe(v, 0, 256);
        let warm = build_with_cache(&rec, &full_p, &stress_cache).expect("nomad");
        track(&stress_cache); variants_built += 1;
        if v < 2 { assert_eq!(warm.hash, build_recipe_uncached(&Recipe::parse(&rec, &style).unwrap(), &full_p).unwrap().hash); hash_matches += 1; }
    }
    for v in 0..4u32 {
        let rec = h::golem_recipe(v);
        assert_eq!(build_with_cache(&rec, &full_p, &stress_cache).unwrap().hash, build_recipe_uncached(&Recipe::parse(&rec, &style).unwrap(), &full_p).unwrap().hash);
        track(&stress_cache); variants_built += 1; hash_matches += 1;
    }
    for rec in [h::valkor_recipe(), h::lyra_recipe()] {
        assert_eq!(build_with_cache(&rec, &geo_p, &stress_cache).unwrap().hash, build_with_cache(&rec, &geo_p, &stress_cache).unwrap().hash);
        track(&stress_cache); variants_built += 1; hash_matches += 1;
    }
    for k in 0..40u64 { assert!(stress_cache.put_raw_bytes(StageId::FacsBodyDeltas, 0xCAFE_0000 + k, vec![(k & 0xff) as u8; 4 * 1024 * 1024])); track(&stress_cache); }
    for k in 0..10u64 { assert!(stress_cache.put_raw_bytes(StageId::ProceduralAtlases, 0xBEEF_0000 + k, vec![(k & 0xff) as u8; 6 * 1024 * 1024])); track(&stress_cache); }
    let st_ev = stress_cache.stats();
    assert!(st_ev.evictions > 0, "expected active LRU evictions");
    let n0_rec = h::nomad_recipe(0, 0, 256);
    assert_eq!(build_with_cache(&n0_rec, &full_p, &stress_cache).unwrap().hash, build_recipe_uncached(&Recipe::parse(&n0_rec, &style).unwrap(), &full_p).unwrap().hash);
    hash_matches += 1;

    let _ = build_with_cache(r#"{"recipe":1,"name":"seed","lods":[],"collider":"none","parts":[{"name":"body","material":"skin_nomad","shape":{"op":"homo_body","sex":"male","subdiv":1}}]}"#, &geo_p, &stress_cache).unwrap();
    let tri_parts: Vec<String> = (0..12).map(|i| format!(r#"{{"name":"b{i}","material":"skin_nomad","shape":{{"op":"homo_body","sex":"male","subdiv":1}}}}"#)).collect();
    let tri_bomb = format!(r#"{{"recipe":1,"name":"tri_bomb","lods":[],"collider":"none","parts":[{}]}}"#, tri_parts.join(","));
    let (tb_w, tb_c) = (build_with_cache(&tri_bomb, &geo_p, &stress_cache).unwrap_err(), build_recipe_uncached(&Recipe::parse(&tri_bomb, &style).unwrap(), &geo_p).unwrap_err());
    assert_eq!((tb_w.code, &tb_w.path), (ErrorCode::Limit, &tb_c.path));
    assert_eq!(tb_w.code, tb_c.code);
    let ops = vec![r#"{"op":"displace","amount":0.01,"octaves":6}"#; 64].join(",");
    let work_bomb = format!(r#"{{"recipe":1,"name":"work_bomb","lods":[],"collider":"none","parts":[{{"name":"b0","material":"skin_nomad","shape":{{"op":"homo_body","sex":"male","subdiv":1}}}},{{"name":"s0","material":"golem_bronze","shape":{{"op":"sphere","radius":1,"subdivisions":5}},"ops":[{ops}]}},{{"name":"s1","material":"golem_bronze","shape":{{"op":"sphere","radius":1,"subdivisions":5}},"ops":[{ops}]}},{{"name":"s2","material":"golem_bronze","shape":{{"op":"sphere","radius":1,"subdivisions":5}},"ops":[{ops}]}}]}}"#);
    let (wb_w, wb_c) = (build_with_cache(&work_bomb, &geo_p, &stress_cache).unwrap_err(), build_recipe_uncached(&Recipe::parse(&work_bomb, &style).unwrap(), &geo_p).unwrap_err());
    assert_eq!((wb_w.code, &wb_w.path, wb_w.measured), (ErrorCode::Limit, &wb_c.path, wb_c.measured));
    track(&stress_cache);

    let report = Json::obj([
        ("test", Json::from("chaos_e2e_2_adversarial_goodhart_hostile_inputs_and_cache_pressure")),
        ("anti_goodhart_traps", Json::obj([("total_traps", Json::from(16u64)), ("rejected", Json::from((n_rej + s_rej) as u64)), ("false_passes", Json::from((n_fp + s_fp) as u64)), ("desert_nomad", nomad_traps), ("ancient_spearman", sp_traps)])),
        ("hostile_mesh_and_solver_torture", torture_j),
        ("stage_cache_pressure", Json::obj([
            ("variants_built", Json::from(variants_built)), ("cold_vs_warm_hash_matches", Json::from(hash_matches)),
            ("peak_bytes_used", Json::from(peak_bytes as u64)), ("max_bytes_cap", Json::from(DEFAULT_STAGE_CACHE_BYTES as u64)),
            ("peak_stage6_bytes_used", Json::from(peak_s6 as u64)), ("max_stage6_cap", Json::from(DEFAULT_STAGE6_CACHE_BYTES as u64)),
            ("evictions", Json::from(st_ev.evictions)), ("tri_bomb_warm_eq_cold", Json::Bool(tb_w.code == tb_c.code && tb_w.path == tb_c.path)),
            ("work_bomb_warm_eq_cold", Json::Bool(wb_w.code == wb_c.code && wb_w.path == wb_c.path && wb_w.measured == wb_c.measured)),
        ])),
    ]);
    h::assert_finite_json(&report, "chaos_e2e_2_report");
    std::fs::write(out_dir().join("chaos_e2e_2_report.json"), report.to_pretty()).expect("write chaos_e2e_2_report.json");
    println!("CHAOS_E2E_2 PASS: goodhart=16/16 rejected, torture=100% fail-closed, cache_peak={:.2}MB<=128MB evictions={} bombs=identical", peak_bytes as f64 / (1024.0 * 1024.0), st_ev.evictions);
}
