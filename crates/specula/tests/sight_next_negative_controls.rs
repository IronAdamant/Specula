#![cfg(feature = "agent")]
#![forbid(unsafe_code)]

//! Sight Next Anti-Goodhart Proof Suite (`<= 450` code LOC):
//! 1. [`sight_next_synthetic_negative_controls_reject_all_8_defect_classes`]: perturbs the live
//!    Spearman & optical buffers with all 8 defect classes and proves EVERY gate FAILS hard.
//! 2. [`sight_next_overhauled_spearman_passes_all_8_domains_cpu_and_vulkan`]: proves the
//!    overhauled live Ancient Spearman PASSES ALL 8 Anti-Goodhart domains on CPU (rest,
//!    SHOUTING RAGE, 35 mm grip, 5 seeds `[41, 17, 42, 103, 289]`) + Live Vulkan (`gpu.validation == 0`).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{atomic::{AtomicU64, Ordering}, mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use specula::launch_client::Client;
use specula::sight::Camera;
use specula_anim::facial::{preset_au, solve_blendshape_weights, Au, AuState, FaceBones};
use specula_anim::interact::{solve_scene, GripKind, HandSide, InteractActor, InteractionContract};
use specula_anim::math::Affine;
use specula_anim::secondary::WindField;
use specula_anim::Skeleton;
use specula_asset_ir::{AssetIR, HandleKind, SkinWeightsIR};
use specula_core::math::{Vec3, Vec4};
use specula_core::{png, Json};
use specula_model::recipe::{build_with_cache, shared_stage_cache, BuildParams};
use specula_model::style::Style;
use specula_model::ModelLandmark;
use specula_sight::geom::{resolve_socket_world, skin_positions_live};
use specula_sight::passes::semantic_optical::{classify_part, SemanticClass};
use specula_sight::{
    audit_corneal_catchlight_v8, audit_ear_morphology, audit_eyelid_cornea_geo,
    audit_foot_proportions, audit_forehead_brow_fury, audit_hair_card_planks, audit_hand_craft_ext,
    audit_oral_depth_and_tongue, audit_relief_floor, audit_specular_craft_multi,
    measure_oral_3d_geometry, CornealCatchlightConfig, EarMorphologyConfig, EyelidCorneaGeoConfig,
    FootProportionsConfig, ForeheadBrowFuryConfig, HairCardPlankConfig, HandCraftExtConfig,
    OralDepthTongueConfig, ReliefFloorConfig, SpecularCraftConfig, SpecularCraftFrame,
};

static GPU_LOCK: Mutex<()> = Mutex::new(());
static SRV_SEQ: AtomicU64 = AtomicU64::new(0);

const SPEARMAN_STYLE: &str = r##"{"style":"ancient_spearman_next","materials":{"skin_warrior":{"color":"#b3907c","roughness":0.68,"specular":0.26,"micro_detail":{"preset":"skin","size":64,"seed":29},"skin":{"preset":"fitzpatrick_3","scatter_strength":0.45,"dual_spec_lobe":0.22}},"hair_dark":{"color":"#211610","roughness":0.38,"specular":0.14,"hair":{"sheen":0.52,"anisotropy":0.74,"eumelanin":0.55,"pheomelanin":0.08}},"beard_dark":{"color":"#231711","roughness":0.76,"specular":0.12,"hair":{"sheen":0.14,"anisotropy":0.70,"eumelanin":0.50,"pheomelanin":0.10}},"linen_loincloth":{"color":"#b6a284","roughness":0.92,"specular":0.06}}}"##;
const STUDIO_KEY_ENV: &str = r##"{"sun_direction":[-0.64,0.56,0.52],"sun_color":"#fff0da","sun_intensity":1.82,"ambient_color":"#9ab0cc","ambient_intensity":0.28,"background":"#242933","exposure":0.95,"tonemap":true,"fxaa":true,"shadow":{"enabled":true}}"##;
const GRAZING_RIM_ENV: &str = r##"{"sun_direction":[0.92,0.22,-0.32],"sun_color":"#fff2dc","sun_intensity":2.35,"ambient_color":"#8ea4c0","ambient_intensity":0.22,"background":"#242933","exposure":0.95,"tonemap":true,"fxaa":true,"shadow":{"enabled":true}}"##;
const SHOUT_AUS: &str = r#"{"au4":1.0,"au5":0.0,"au7":0.85,"au9":0.55,"au17":0.55,"au23":0.0,"au24":0.0,"au10":1.0,"au16":1.0,"au20":0.95,"au25":1.0,"au26":0.75,"au27":1.0}"#;

fn spearman_recipe(hair_seed: u64) -> String {
    format!(
        r##"{{"recipe":1,"name":"ancient_spearman_next","lods":[],"rig":{{"homo":{{"sex":"male","stature":1.80,"build":-0.10,"age":20,"traits":{{"shoulders":0.90,"chest":1.15,"waist":-1.35,"hips":-0.75,"biceps":1.15,"neck":0.85,"thighs":0.95,"calves":0.95}},"overrides":{{"torso_waist":0.91,"torso_hips":0.92,"eye.spacing":0.064,"eye.opening":0.0288,"eye.height":0.0104,"eye.tilt":3.5,"nose.length":0.054,"nose.projection":0.0160,"nose.breadth":0.035,"nose.root":0.014,"mouth.breadth":0.052,"mouth.red_upper":0.0095,"mouth.red_lower":0.0120,"mouth.upper_protrusion":0.0067,"mouth.lower_protrusion":0.0030,"mouth.sulcus_depth":0.0052,"jaw.breadth":0.114,"brow.ridge":0.009,"brow.length":0.0442,"cheek.prominence":0.013,"ear.length":0.0642,"ear.tilt":15.0,"ear.protrusion":0.018,"iris_ratio":0.475}},"expressions_full":true,"hands":true}}}},"parts":[{{"name":"body","material":"skin_warrior","shape":{{"op":"homo_body","sex":"male","stature":1.80,"build":-0.10,"age":20,"traits":{{"shoulders":0.90,"chest":1.15,"waist":-1.35,"hips":-0.75,"biceps":1.15,"neck":0.85,"thighs":0.95,"calves":0.95}},"overrides":{{"torso_waist":0.91,"torso_hips":0.92,"eye.spacing":0.064,"eye.opening":0.0288,"eye.height":0.0104,"eye.tilt":3.5,"nose.length":0.054,"nose.projection":0.0160,"nose.breadth":0.035,"nose.root":0.014,"mouth.breadth":0.052,"mouth.red_upper":0.0095,"mouth.red_lower":0.0120,"mouth.upper_protrusion":0.0067,"mouth.lower_protrusion":0.0030,"mouth.sulcus_depth":0.0052,"jaw.breadth":0.114,"brow.ridge":0.009,"brow.length":0.0442,"cheek.prominence":0.013,"ear.length":0.0642,"ear.tilt":15.0,"ear.protrusion":0.018,"iris_ratio":0.475}},"subdiv":1,"head_detail":true,"muscle":0.95,"stubble":0.72,"expressions_full":true,"hands":true,"colors":{{"skin":"#b3907c","lip":"#916658","iris":"#3c2616"}},"surface_tier":"atlas","atlas_size":512}}}},{{"name":"hair","material":"hair_dark","shape":{{"op":"pilus","host":"body","style":"short_crop","cards":true,"length":0.055,"curl":"II","density":1.35,"volume":1.05,"eumelanin":2.45,"pheomelanin":0.12,"lod":0,"seed":{hair_seed}}}}},{{"name":"beard","material":"beard_dark","shape":{{"op":"pilus","host":"body","style":"full_beard","cards":true,"length":0.044,"curl":"III","density":1.35,"volume":1.02,"eumelanin":2.35,"pheomelanin":0.13,"lod":0,"seed":43}}}},{{"name":"brows","material":"hair_dark","shape":{{"op":"pilus","host":"body","style":"brows","cards":true,"density":1.35,"volume":1.25,"eumelanin":2.45,"lod":0,"seed":47}}}},{{"name":"lashes","material":"hair_dark","shape":{{"op":"pilus","host":"body","style":"lashes","eumelanin":3.4,"lod":0,"seed":53}}}},{{"name":"loincloth","material":"linen_loincloth","shape":{{"op":"garment","preset":"loincloth","host":"body","hem":0.46,"ease_m":0.005,"fabric":"linen","trim_color":"#54361d","chains":true}}}}]}}"##
    )
}

fn build_spearman_seed(hair_seed: u64) -> (specula_model::Model, Skeleton, AssetIR) {
    let style = Style::parse(SPEARMAN_STYLE).expect("style");
    let built = build_with_cache(&spearman_recipe(hair_seed), &BuildParams::new(&style), shared_stage_cache()).expect("build");
    let skel = Skeleton::from_rig(built.rig.as_ref().expect("rig")).expect("skel");
    let ir = AssetIR::from_specula_model(&built, Some(&skel)).expect("ir");
    (built, skel, ir)
}

fn eval_and_skin(ir: &AssetIR, lib: &specula_model::morph::BlendshapeLibrary, skel: &Skeleton, wmap: &BTreeMap<String, f32>, model_bones: &[Affine]) -> Vec<[f32; 3]> {
    let (mut morphed, mut nrms) = (ir.clone(), ir.geometry.normals.clone());
    lib.eval_library_cpu(wmap, &mut morphed.geometry.positions, Some(&mut nrms));
    morphed.geometry.normals = nrms;
    let mut skin = Vec::with_capacity(skel.len());
    skel.skin_matrices(model_bones, &mut skin);
    skin_positions_live(&morphed, &skin.iter().map(Affine::to_cols_array).collect::<Vec<_>>(), Affine::IDENTITY.to_cols_array())
}

fn pose_shout(ir: &AssetIR, lib: &specula_model::morph::BlendshapeLibrary, skel: &Skeleton) -> Vec<[f32; 3]> {
    let mut st = preset_au("angry").expect("angry");
    for (au, v) in [(Au::Au4, 1.0), (Au::Au5, 0.0), (Au::Au7, 0.85), (Au::Au9, 0.55), (Au::Au17, 0.55), (Au::Au23, 0.0), (Au::Au24, 0.0), (Au::Au10, 1.0), (Au::Au16, 1.0), (Au::Au20, 0.95), (Au::Au25, 1.0), (Au::Au26, 0.75), (Au::Au27, 1.0)] { st.set(au, v); }
    st.clamp_all();
    let (mut deltas, mut pose, mut mb) = (Vec::new(), skel.rest_pose(), Vec::with_capacity(skel.len()));
    FaceBones::of(skel).solve_hybrid(&st, None, &mut deltas);
    FaceBones::apply_to_pose(&deltas, &mut pose);
    skel.model_space(&pose, &mut mb);
    eval_and_skin(ir, lib, skel, &solve_blendshape_weights(&st, [0.0; 2], [0.0; 2]).to_weight_map(1e-4), &mb)
}

fn pose_grip_r(ir: &AssetIR, lib: &specula_model::morph::BlendshapeLibrary, skel: &Skeleton, landmarks: &[ModelLandmark], radius_m: f32) -> Vec<[f32; 3]> {
    let prop_lms = [ModelLandmark { name: "prop.grip".into(), bone_idx: None, pos: [0.0; 3], frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], radius_m }];
    let grip = [InteractionContract::Grip { hand: HandSide::Right, target_entity: 2, target_landmark: "prop.grip".into(), grip_kind: GripKind::Power, grip_shape: None, grip_radius_m: radius_m, thumb_oppose: true, pole_hint: None }];
    let mut actors = [
        InteractActor { entity_id: 1, world_transform: Affine::IDENTITY, skeleton: Some(skel), base_pose: Some(skel.rest_pose()), landmarks, parent_socket: None, interactions: &grip, facial: None, time_s: 0.0, lip_flap: 0.0, secondary: None, wind: WindField::calm(), secondary_dt_s: 0.0 },
        InteractActor { entity_id: 2, world_transform: Affine::translate([-0.26, 1.05, 0.32]), skeleton: None, base_pose: None, landmarks: &prop_lms, parent_socket: None, interactions: &[], facial: None, time_s: 0.0, lip_flap: 0.0, secondary: None, wind: WindField::calm(), secondary_dt_s: 0.0 },
    ];
    let actor = &solve_scene(&mut actors).actors[&1];
    assert!(actor.grips[0].has_hand_bones && !actor.grips[0].missing_target, "grip solve failed");
    eval_and_skin(ir, lib, skel, &solve_blendshape_weights(&AuState::zero(), [0.0, 1.0], [0.0, 1.0]).to_weight_map(1e-4), &actor.model_bones)
}

fn loop_verts(ir: &AssetIR, needle: &str) -> Vec<usize> {
    let tris = ir.geometry.indices.as_chunks::<3>().0;
    let mut seen = vec![false; ir.geometry.positions.len()];
    if let Some(prov) = ir.provenance.as_ref() {
        for e in &prov.entries {
            if let HandleKind::DrivenBy(s) = &e.handle {
                if s.strip_prefix("loop::").is_some_and(|l| l.eq_ignore_ascii_case(needle)) {
                    for &(s0, e0) in &e.triangle_ranges {
                        for tri in &tris[(s0 as usize).min(tris.len())..(e0 as usize).min(tris.len())] {
                            for &vi in tri { if let Some(slot) = seen.get_mut(vi as usize) { *slot = true; } }
                        }
                    }
                }
            }
        }
    }
    seen.into_iter().enumerate().filter_map(|(i, b)| b.then_some(i)).collect()
}

fn submesh_verts(ir: &AssetIR, pred: impl Fn(&str, &str) -> bool) -> Vec<usize> {
    let tris = ir.geometry.indices.as_chunks::<3>().0;
    let mut seen = vec![false; ir.geometry.positions.len()];
    for sm in &ir.geometry.submeshes {
        let mn = ir.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
        if !pred(&sm.name.to_ascii_lowercase(), &mn.to_ascii_lowercase()) { continue; }
        let (s, e) = (((sm.first_index as usize) / 3).min(tris.len()), (((sm.first_index + sm.index_count) as usize) / 3).min(tris.len()));
        for tri in &tris[s..e] { for &vi in tri { if let Some(slot) = seen.get_mut(vi as usize) { *slot = true; } } }
    }
    seen.into_iter().enumerate().filter_map(|(i, b)| b.then_some(i)).collect()
}

fn bone_w(ir: &AssetIR, vi: usize, bone_id: u16) -> f32 {
    match ir.geometry.skin.as_ref() {
        Some(SkinWeightsIR::Four { joints, weights }) => (0..4).filter(|&k| joints[vi][k] == bone_id).map(|k| weights[vi][k]).sum(),
        Some(SkinWeightsIR::Eight { joints, weights }) => (0..8).filter(|&k| joints[vi][k] == bone_id).map(|k| weights[vi][k]).sum(),
        None => 0.0,
    }
}

fn put4(buf: &mut [u8], w: u32, x: u32, y: u32, c: [u8; 4]) {
    let o = ((y * w + x) * 4) as usize;
    buf[o..o + 4].copy_from_slice(&c);
}

#[test]
fn sight_next_synthetic_negative_controls_reject_all_8_defect_classes() {
    let (built, skel, ir) = build_spearman_seed(41);
    let lib = built.extras.blendshapes.as_ref().expect("blendshapes");
    let (rest, shout) = (&ir.geometry.positions, pose_shout(&ir, lib, &skel));
    let sk_ir = ir.skeleton.as_ref().expect("skel ir");
    let worlds = sk_ir.world_transforms();

    // 1. Barrel-dome chest + flat spine + Popeye forearm inversion -> relief_floor FAILS hard.
    let mut p_body = rest.clone();
    let (chest_t, y_hips, y_neck) = (worlds[sk_ir.find("chest").unwrap()].t, worlds[sk_ir.find("hips").unwrap()].t[1], worlds[sk_ir.find("neck").unwrap()].t[1]);
    let (y_chest, z_mid) = (chest_t[1], chest_t[2]);
    let (ua_id, fa_id) = (sk_ir.find("upperarm_l").unwrap() as u16, sk_ir.find("forearm_l").unwrap() as u16);
    let (sh_p, el_p, wr_p) = (worlds[ua_id as usize].t, worlds[fa_id as usize].t, worlds[sk_ir.find("hand_l").unwrap()].t);
    for (vi, p) in p_body.iter_mut().enumerate() {
        if p[0].abs() <= 0.14 && p[1] >= y_chest - 0.14 && p[1] <= y_neck && p[2] > z_mid {
            p[2] = z_mid + 0.115 - 0.25 * p[0] * p[0];
        }
        if p[0].abs() <= 0.11 && p[1] >= y_hips && p[1] <= y_chest + 0.06 && p[2] < z_mid {
            p[2] = z_mid - 0.105;
        }
        let scale_seg = |p: &mut [f32; 3], a: [f32; 3], b: [f32; 3], k_s: f32| {
            let t = ((p[1] - a[1]) / (b[1] - a[1])).clamp(0.0, 1.0);
            for k in 0..3 { let ax = a[k] + (b[k] - a[k]) * t; p[k] = ax + (p[k] - ax) * k_s; }
        };
        if bone_w(&ir, vi, ua_id) > 0.5 { scale_seg(p, sh_p, el_p, 0.72); }
        else if bone_w(&ir, vi, fa_id) > 0.5 { scale_seg(p, el_p, wr_p, 1.32); }
    }
    let rel_bad = audit_relief_floor(&ir, &p_body, &ReliefFloorConfig { muscle: 0.95, ..Default::default() });
    assert!(!rel_bad.passed && rel_bad.failures.len() >= 3, "NEG[1] relief_floor: {rel_bad:?}");

    // 2. Flat duck foot (crushed arch + hovering splayed toes) -> G6 FAILS hard.
    let mut p_foot = rest.clone();
    for p in &mut p_foot {
        if p[0] > 0.0 && p[1] < 0.08 {
            if p[1] < 0.034 { p[1] = 0.001; }
            if p[2] > 0.14 { p[1] += 0.008; p[0] = 0.08 + (p[0] - 0.08) * 1.35; }
        }
    }
    let foot_bad = audit_foot_proportions(&ir, &p_foot, &FootProportionsConfig::default());
    assert!(!foot_bad.passed && foot_bad.failures.len() >= 2, "NEG[2] G6 foot: {foot_bad:?}");

    // 3. Boxy fingers & splayed fork hand -> G5-ext FAILS hard.
    let mut p_hand = rest.clone();
    let r_f: Vec<u16> = ["index", "middle", "ring", "pinky"].iter().flat_map(|d| [1, 2, 3].map(|k| format!("{d}_{k}_r"))).filter_map(|n| sk_ir.find(&n).map(|i| i as u16)).collect();
    let hr_p = worlds[sk_ir.find("hand_r").unwrap()].t;
    for (vi, p) in p_hand.iter_mut().enumerate() {
        if r_f.iter().any(|&b| bone_w(&ir, vi, b) > 0.35) { p[2] = hr_p[2] + (p[2] - hr_p[2]) * 2.2; p[0] = hr_p[0] + (p[0] - hr_p[0]) * 1.30; }
    }
    let hand_bad = audit_hand_craft_ext(&ir, &p_hand, &p_hand, &HandCraftExtConfig { side: "r".into(), is_gripped: false, ..Default::default() });
    assert!(!hand_bad.passed, "NEG[3] G5 hand: {hand_bad:?}");

    // 4. High alien forehead (+24 mm hairline) + flat un-dropped shout brows -> G1 FAILS hard.
    let (mut p_fh_r, mut p_fh_s) = (rest.clone(), shout.clone());
    for vi in submesh_verts(&ir, |s, m| (s.contains("hair") || m.contains("hair")) && !s.contains("brow") && !s.contains("beard") && !s.contains("lash")) { p_fh_r[vi][1] += 0.024; }
    for vi in submesh_verts(&ir, |s, m| s.contains("brow") || m.contains("brow")) { p_fh_s[vi] = p_fh_r[vi]; }
    let g1_bad = audit_forehead_brow_fury(&ir, &p_fh_r, Some(&p_fh_s), &ForeheadBrowFuryConfig::default());
    assert!(!g1_bad.passed && g1_bad.failures.len() >= 3, "NEG[4] G1 forehead/brow: {g1_bad:?}");

    // 5. Flat cornea + erased eyelid crease (G2-geo) + 1-px catchlight loophole (G2-opt) -> FAIL hard.
    let mut p_eye = rest.clone();
    let eye_c = ir.sockets.iter().find(|s| s.name == "head.eye_l.center" || s.name == "head.eye_l.pupil").map_or([0.032, 1.645, 0.082], |s| resolve_socket_world(&ir, s).0);
    for vi in submesh_verts(&ir, |s, m| (s.contains("eye") || m.contains("eye")) && !s.contains("lid")) {
        if p_eye[vi][0] > 0.002 {
            let d = [p_eye[vi][0] - eye_c[0], p_eye[vi][1] - eye_c[1], p_eye[vi][2] - eye_c[2]];
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
            for k in 0..3 { p_eye[vi][k] = eye_c[k] + d[k] * (0.0123 / l); }
        }
    }
    for vi in loop_verts(&ir, "face.eyelid_crease") { p_eye[vi][2] += 0.005; }
    let g2_bad = audit_eyelid_cornea_geo(&ir, &p_eye, &EyelidCorneaGeoConfig::default());
    assert!(!g2_bad.passed && g2_bad.cornea_dome_apex_mm < 0.2, "NEG[5-geo] G2 cornea/lid: {g2_bad:?}");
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
    let c8_bad = audit_corneal_catchlight_v8(96, 96, &epbr, &ealb, Some(&espec), &edid, &edep, &CornealCatchlightConfig::sight_next(vec![5]));
    assert!(!c8_bad.passed && c8_bad.catchlight_cluster_px < 6, "NEG[5-opt] G2 catchlight: {c8_bad:?}");

    // 6. Round-bean glued ear -> G4 FAILS hard.
    let mut p_ear = rest.clone();
    let evs: Vec<usize> = loop_verts(&ir, "face.ear").into_iter().filter(|&v| p_ear[v][0] > 0.01).collect();
    let (emy, emx) = (evs.iter().map(|&v| p_ear[v][1]).sum::<f32>() / evs.len().max(1) as f32, evs.iter().map(|&v| p_ear[v][0]).fold(f32::INFINITY, f32::min));
    for vi in evs { p_ear[vi][1] = emy + (p_ear[vi][1] - emy) * 0.58; p_ear[vi][0] = emx + (p_ear[vi][0] - emx) * 0.25; }
    let g4_bad = audit_ear_morphology(&ir, &p_ear, &EarMorphologyConfig::default());
    assert!(!g4_bad.passed && g4_bad.failures.len() >= 3, "NEG[6] G4 ear: {g4_bad:?}");

    // 7. Flat-black 2D oral billboard + 23 mm lip flare -> G3 CPU & Optical FAIL hard.
    let mut p_oral = shout.clone();
    let tz = submesh_verts(&ir, |s, m| s.contains("teeth") || m.contains("teeth")).into_iter().map(|v| p_oral[v][2]).fold(f32::NEG_INFINITY, f32::max);
    for vi in submesh_verts(&ir, |s, m| s.contains("oral") || s.contains("tongue") || m.contains("oral") || m.contains("tongue")) { p_oral[vi][2] = tz - 0.006; }
    for lp in ["face.mouth_upper_lip", "face.mouth_lower_lip"] { for vi in loop_verts(&ir, lp) { p_oral[vi][2] = tz + 0.023; } }
    let (th_b, tg_b, fl_b) = measure_oral_3d_geometry(&ir, &p_oral);
    assert!(th_b < 40.0 && tg_b < 18.0 && fl_b > 7.5, "NEG[7-cpu] th={th_b:.1} tg={tg_b:.1} fl={fl_b:.1}");
    let inv_o = Camera::new(Vec3::new(0.0, 0.0, 0.24), Vec3::ZERO, 22.0).view_proj(96, 96).inverse().expect("inv_o").cols;
    let (mut opbr, onrm, oorm, mut odid, mut odep) = (vec![120u8; 96 * 96 * 4], [128u8, 128, 255, 255].repeat(96 * 96), [255u8, 200, 0, 255].repeat(96 * 96), vec![1u32; 96 * 96], vec![0.25f32; 96 * 96]);
    for py in 30..66u32 { for px in 22..74u32 {
        let i = (py * 96 + px) as usize;
        if py < 38 { odid[i] = 2; odep[i] = 0.26; put4(&mut opbr, 96, px, py, [220, 215, 205, 255]); }
        else { odid[i] = 3; odep[i] = 0.255; put4(&mut opbr, 96, px, py, [4, 4, 5, 255]); }
    } }
    let g3_bad = audit_oral_depth_and_tongue(96, 96, &opbr, &onrm, &oorm, &odid, &odep, &inv_o, &OralDepthTongueConfig { teeth_ids: vec![2], tongue_ids: vec![4], oral_cavity_ids: vec![3], expr_lip_flare_over_teeth_mm: Some(23.0), ..Default::default() });
    assert!(!g3_bad.passed && g3_bad.failures.len() >= 4, "NEG[7-opt] G3 oral: {g3_bad:?}");

    // 8. Flat glued hair cards (G7-CPU) + dead Play-Doh hair & 0.98 chalky skin (G7-OPT) -> FAIL hard.
    let mut p_hair = rest.clone();
    let hc = worlds[sk_ir.find("head").unwrap()].t;
    for vi in submesh_verts(&ir, |s, _| s.contains("__pilus_cards_hair")) {
        let d = [p_hair[vi][0] - hc[0], p_hair[vi][1] - hc[1], p_hair[vi][2] - hc[2]];
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
        for k in 0..3 { p_hair[vi][k] = hc[k] + d[k] * ((l - 0.011).max(0.06) / l); }
    }
    let h_bad = audit_hair_card_planks(&ir, &p_hair, &HairCardPlankConfig::sight_next_volumetric());
    assert!(!h_bad.passed, "NEG[8-cpu] G7 hair: {h_bad:?}");
    let (mut s_spc, mut s_orm, s_nrm, mut s_did, s_dep) = (vec![6u8; 64 * 64 * 4], vec![255u8; 64 * 64 * 4], [128u8, 128, 255, 255].repeat(64 * 64), vec![1u32; 64 * 64], vec![0.3f32; 64 * 64]);
    for py in 0..64u32 { for px in 0..64u32 {
        let i = (py * 64 + px) as usize;
        if py < 32 { s_did[i] = 2; put4(&mut s_orm, 64, px, py, [255, 184, 0, 255]); put4(&mut s_spc, 64, px, py, [10, 10, 10, 255]); }
        else { s_did[i] = 1; put4(&mut s_orm, 64, px, py, [255, 250, 0, 255]); put4(&mut s_spc, 64, px, py, [3, 3, 3, 255]); }
    } }
    let cmap = BTreeMap::from([(1u32, SemanticClass::Skin), (2u32, SemanticClass::HairCard)]);
    let fr = SpecularCraftFrame { label: "chalk", width: 64, height: 64, specular_rgba: &s_spc, orm_rgba: &s_orm, normals_rgba: &s_nrm, depth: &s_dep, draw_ids: &s_did, inv_view_proj: inv_o };
    let sc_bad = audit_specular_craft_multi(&[fr], &cmap, &SpecularCraftConfig { require_skin: true, require_hair: true, ..Default::default() });
    assert!(!sc_bad.passed && sc_bad.failures.len() >= 4, "NEG[8-opt] G7 spec: {sc_bad:?}");
    println!("SYNTH_NEG: ALL 8/8 defect classes REJECTED (rel={} foot={} hand={} g1={} g2={} g4={} g3={} g7={})", rel_bad.failures.len(), foot_bad.failures.len(), hand_bad.failures.len(), g1_bad.failures.len(), g2_bad.failures.len(), g4_bad.failures.len(), g3_bad.failures.len(), sc_bad.failures.len());
}

struct Server { child: Child, port: u16, root: PathBuf, stderr: Arc<Mutex<Vec<String>>> }
impl Drop for Server {
    fn drop(&mut self) {
        if std::thread::panicking() { if let Ok(g) = self.stderr.lock() { eprintln!("--- SN STDERR ---\n{}", g.join("\n")); } }
        let _ = self.child.kill(); let _ = self.child.wait(); let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn spawn_server() -> Server {
    let root = std::env::temp_dir().join(format!("specula_sn_pos_{}_{}", std::process::id(), SRV_SEQ.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&root);
    let proj = root.join("project");
    std::fs::create_dir_all(proj.join("assets/recipes")).expect("mkdir");
    std::fs::write(proj.join("assets/style.json"), SPEARMAN_STYLE).expect("write style");
    std::fs::write(proj.join("assets/recipes/spearman.json"), spearman_recipe(41)).expect("write recipe");
    let at = |n: &str| root.join(n).display().to_string();
    let mut child = Command::new(env!("CARGO_BIN_EXE_specula"))
        .args(["--headless", "--port", "0", "--tools-default", "core", "--response-format", "detailed", "--reviewer", "sk1", "--settings", &at("settings"), "--captures", &at("captures"), "--worlds", &at("worlds"), "--cache", &at("cache"), "--trace", &at("trace"), "--project"])
        .arg(&proj).current_dir(&root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().expect("spawn");
    let (stderr, (tx, rx)) = (Arc::new(Mutex::new(Vec::new())), mpsc::channel::<String>());
    let (sink, err) = (stderr.clone(), child.stderr.take().expect("stderr"));
    let mut srv = Server { child, port: 0, root, stderr };
    std::thread::spawn(move || { for line in BufReader::new(err).lines().map_while(Result::ok) { if let Ok(mut g) = sink.lock() { g.push(line.clone()); } let _ = tx.send(line); } });
    let deadline = Instant::now() + Duration::from_secs(90);
    srv.port = loop {
        if let Ok(Some(st)) = srv.child.try_wait() { panic!("engine exited early: {st}"); }
        let rem = deadline.saturating_duration_since(Instant::now());
        assert!(!rem.is_zero(), "timed out waiting for MCP port");
        if let Ok(line) = rx.recv_timeout(rem.min(Duration::from_millis(200))) {
            if let Some(p) = line.find("MCP at http://127.0.0.1:").and_then(|pos| line[pos + 24..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u16>().ok()) {
                std::thread::spawn(move || for _ in rx {}); break p;
            }
        }
    };
    srv
}

fn j(s: &str) -> Json { Json::parse(s).expect("json") }
fn v3(p: [f64; 3]) -> Json { Json::arr(p.map(Json::from)) }

fn call_ok(c: &mut Client, tool: &str, args: Json) -> Json {
    let deadline = Instant::now() + Duration::from_secs(240);
    loop {
        let r = c.call(tool, args.clone()).unwrap_or_else(|e| panic!("{tool}: {e:?}"));
        let parsed = Json::parse(&r.text).unwrap_or_else(|e| panic!("{tool} parse: {e}\n{}", r.text));
        if r.is_error && parsed.get("error").and_then(Json::as_str) == Some("still_building") && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(200)); continue;
        }
        assert!(!r.is_error, "{tool} error: {}", r.text);
        return parsed;
    }
}

fn capture_form(c: &mut Client, eye: [f64; 3], tgt: [f64; 3], fov: f64, w: u32, h: u32, form: Option<&str>) -> Vec<u8> {
    let mut fs = vec![("eye", v3(eye)), ("target", v3(tgt)), ("fov_y_deg", Json::from(fov)), ("width", Json::from(w)), ("height", Json::from(h)), ("time_s", Json::from(0.0))];
    if let Some(f) = form { fs.push(("form", Json::from(f))); }
    let (ans, imgs) = c.call_with_images("sight_frame", Json::obj(fs)).expect("sight_frame");
    assert!(!ans.is_error, "sight_frame({form:?}): {}", ans.text);
    let raw = imgs.into_iter().next().unwrap_or_else(|| {
        let resp = Json::parse(&ans.text).expect("resp");
        std::fs::read(resp.get("image").and_then(|im| im.get("path").and_then(Json::as_str).or_else(|| im.as_str())).expect("path")).expect("png")
    });
    png::decode(&raw).expect("decode").rgba
}

type RasterMasks = (Vec<u32>, Vec<f32>, [[f32; 4]; 4], BTreeMap<u32, SemanticClass>);

fn rasterize_masks(ir: &AssetIR, pos: &[[f32; 3]], eye: [f64; 3], tgt: [f64; 3], fov: f64, w: u32, h: u32) -> RasterMasks {
    let vp = Camera::new(Vec3::new(eye[0] as f32, eye[1] as f32, eye[2] as f32), Vec3::new(tgt[0] as f32, tgt[1] as f32, tgt[2] as f32), fov as f32).view_proj(w, h);
    let (inv, wu, hu, n) = (vp.inverse().expect("inv").cols, w as usize, h as usize, (w * h) as usize);
    let (mut dids, mut depth, mut cls_map, tris) = (vec![0u32; n], vec![0.0f32; n], BTreeMap::new(), ir.geometry.indices.as_chunks::<3>().0);
    let proj = |p: [f32; 3]| -> Option<[f32; 3]> {
        let h4 = vp.mul_vec4(Vec4::new(p[0], p[1], p[2], 1.0));
        if !h4.w.is_finite() || h4.w <= 1e-4 { return None; }
        let (x, y, z) = (h4.x / h4.w, h4.y / h4.w, h4.z / h4.w);
        (z > 0.0 && z <= 1.0).then_some([(x * 0.5 + 0.5) * w as f32, (y * 0.5 + 0.5) * h as f32, z])
    };
    for (si, sm) in ir.geometry.submeshes.iter().enumerate() {
        let did = (si + 1) as u32;
        let cls = classify_part(&sm.name, ir.materials.get(sm.material_index).map_or("", |m| m.name.as_str()));
        cls_map.insert(did, cls);
        let (s, e) = (((sm.first_index as usize) / 3).min(tris.len()), (((sm.first_index + sm.index_count) as usize) / 3).min(tris.len()));
        for &t in &tris[s..e] {
            let (Some(a), Some(b), Some(c)) = (proj(pos[t[0] as usize]), proj(pos[t[1] as usize]), proj(pos[t[2] as usize])) else { continue };
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if if cls.is_alpha_hair() { area.abs() < 1e-5 } else { area > -1e-5 } { continue; }
            let inv_a = 1.0 / area;
            let (x0, x1) = (a[0].min(b[0]).min(c[0]).floor().max(0.0) as usize, a[0].max(b[0]).max(c[0]).ceil().min(wu as f32 - 1.0) as usize);
            let (y0, y1) = (a[1].min(b[1]).min(c[1]).floor().max(0.0) as usize, a[1].max(b[1]).max(c[1]).ceil().min(hu as f32 - 1.0) as usize);
            for py in y0..=y1 {
                let fy = py as f32 + 0.5;
                for px in x0..=x1 {
                    let fx = px as f32 + 0.5;
                    let w0 = ((b[0] - fx) * (c[1] - fy) - (b[1] - fy) * (c[0] - fx)) * inv_a;
                    let w1 = ((c[0] - fx) * (a[1] - fy) - (c[1] - fy) * (a[0] - fx)) * inv_a;
                    let w2 = 1.0 - w0 - w1;
                    if w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4 {
                        let z = w0 * a[2] + w1 * b[2] + w2 * c[2];
                        let gi = py * wu + px;
                        if z > depth[gi] { depth[gi] = z; dids[gi] = did; }
                    }
                }
            }
        }
    }
    (dids, depth, inv, cls_map)
}

#[test]
fn sight_next_overhauled_spearman_passes_all_8_domains_cpu_and_vulkan() {
    let _ = specula::stage_disk_cache::attach_test_stage_disk_cache_from_env();
    let (built, skel, ir) = build_spearman_seed(41);
    let lib = built.extras.blendshapes.as_ref().expect("blendshapes");
    let (rest, shout, grip) = (&ir.geometry.positions, pose_shout(&ir, lib, &skel), pose_grip_r(&ir, lib, &skel, &built.extras.landmarks, 0.0175));
    let mut all_fails: Vec<String> = Vec::new();

    // 1. Body/Arms Relief Floor
    let rel = audit_relief_floor(&ir, rest, &ReliefFloorConfig { muscle: 0.95, ..Default::default() });
    println!("POS[1] relief: pass={} pec={:.2} stern={:.2} sulc={:.2} spine={:.2} bic/fa={:.3} el/bic={:.3} quad={:.2} gast={:.2} fails={:?}", rel.passed, rel.pec_belly_proj_mm, rel.sternal_cleft_depth_mm, rel.pec_sulcus_depth_mm, rel.spinal_furrow_depth_mm, rel.biceps_to_forearm_width_ratio, rel.elbow_to_biceps_girth_ratio, rel.quad_rectus_relief_mm, rel.gastroc_bilobe_cleft_mm, rel.failures);
    if !rel.passed { all_fails.push(format!("D1_relief: {:?}", rel.failures)); }

    // 2. Gate G6 Feet (L & R)
    for side in ["l", "r"] {
        let foot = audit_foot_proportions(&ir, rest, &FootProportionsConfig { side: side.into(), ..Default::default() });
        println!("POS[2-{side}] G6 foot: pass={} arch={:.2} lat={:.2} toes={} ratios={:?} gap={:.2} pulp={:.2} nail={:.3} slope={:.1} fails={:?}", foot.passed, foot.medial_arch_clearance_mm, foot.lateral_border_clearance_mm, foot.toe_count_detected, foot.toe_free_ratios, foot.max_inter_toe_gap_mm, foot.max_toe_pulp_y_mm, foot.max_nail_width_ratio, foot.dorsal_ball_to_web_slope_deg, foot.failures);
        if !foot.passed { all_fails.push(format!("D2_foot_{side}: {:?}", foot.failures)); }
    }

    // 3. Gate G5-ext Hands (REST L/R + GRIP35 R)
    for side in ["l", "r"] {
        let hr = audit_hand_craft_ext(&ir, rest, rest, &HandCraftExtConfig { side: side.into(), is_gripped: false, ..Default::default() });
        println!("POS[3-rest-{side}] G5 hand: pass={} circ={:.3} h4={:.4} mcp={:.2} web={:?} th_d={:.3} fails={:?}", hr.passed, hr.max_finger_circularity, hr.max_finger_h4_ratio, hr.mcp_knuckle_mod_mm, hr.web_pair_gaps_mm, hr.thumb_base_depth_ratio, hr.failures);
        if !hr.passed { all_fails.push(format!("D3_hand_rest_{side}: {:?}", hr.failures)); }
    }
    let hg = audit_hand_craft_ext(&ir, rest, &grip, &HandCraftExtConfig { side: "r".into(), is_gripped: true, ..Default::default() });
    println!("POS[3-grip-r] G5 hand: pass={} circ={:.3} h4={:.4} mcp={:.2} ext={:.1} idx={:.1} pnk={:.1} th_lock={:.2} th_d={:.3} web={:?} fails={:?}", hg.passed, hg.max_finger_circularity, hg.max_finger_h4_ratio, hg.mcp_knuckle_mod_mm, hg.gripped_wrist_ext_deg, hg.index_total_curl_deg, hg.pinky_total_curl_deg, hg.thumb_lock_clearance_mm, hg.thumb_base_depth_ratio, hg.web_pair_gaps_mm, hg.failures);
    if !hg.passed { all_fails.push(format!("D3_hand_grip_r: {:?}", hg.failures)); }

    // 4. Gate G1 Forehead/Brows/Fury + 5-seed trichion_third_ratio >= 0.270 & G7 hair
    let g1 = audit_forehead_brow_fury(&ir, rest, Some(&shout), &ForeheadBrowFuryConfig::default());
    println!("POS[4] G1 brow/fury: pass={} fh_p95={:.1} third={:.3} ovh={:.2} gap={:.2} band={:.2} drop={:.2} tilt={:.1} knit={:.2} dz={:.2} fails={:?}", g1.passed, g1.forehead_p95_dihedral_deg, g1.trichion_third_ratio, g1.brow_overhang_over_cornea_mm, g1.rest_brow_gap_mm, g1.rest_brow_band_mm, g1.fury_medial_brow_drop_mm, g1.fury_brow_v_tilt_deg, g1.fury_medial_knit_mm, g1.fury_corrugator_dz_mm, g1.failures);
    if !g1.passed { all_fails.push(format!("D4_g1_seed41: {:?}", g1.failures)); }
    for seed in [17u64, 42, 103, 289] {
        let (_, _, sir) = build_spearman_seed(seed);
        let sg1 = audit_forehead_brow_fury(&sir, &sir.geometry.positions, None, &ForeheadBrowFuryConfig::default());
        let sh = audit_hair_card_planks(&sir, &sir.geometry.positions, &HairCardPlankConfig::sight_next_volumetric());
        println!("POS[4/8-s{seed}] third={:.3} g1={} hair={} root={:.2} p90={:.2} curve={:.1} sil={:.4}", sg1.trichion_third_ratio, sg1.passed, sh.passed, sh.max_root_anchor_float_mm, sh.p90_tip_loft_mm, sh.mean_cross_section_curve_deg, sh.silhouette_strand_breakup);
        if !sg1.passed { all_fails.push(format!("D4_g1_s{seed}: {:?}", sg1.failures)); }
        if !sh.passed { all_fails.push(format!("D8_hair_s{seed}: {:?}", sh.failures)); }
    }

    // 5. Gate G2-geo Eyelids & Cornea
    let g2 = audit_eyelid_cornea_geo(&ir, rest, &EyelidCorneaGeoConfig::default());
    println!("POS[5] G2-geo eye: pass={} supra={:.2} wrap={:.2} lo_roll={:.2} sclera={:.2} apex={:.2} fails={:?}", g2.passed, g2.supratarsal_concavity_mm, g2.pretarsal_wrap_gap_mm, g2.lower_orbicularis_roll_mm, g2.sclera_radius_mm, g2.cornea_dome_apex_mm, g2.failures);
    if !g2.passed { all_fails.push(format!("D5_g2_geo: {:?}", g2.failures)); }

    // 6. Gate G4 Ear & Lobule
    let g4 = audit_ear_morphology(&ir, rest, &EarMorphologyConfig::default());
    println!("POS[6] G4 ear: pass={} h={:.1} w={:.1} asp={:.3} hang={:.2} int={:.2} clr={:.2} concha={:.2} scapha={:.2} tragus={:.2} fails={:?}", g4.passed, g4.ear_height_mm, g4.ear_width_mm, g4.ear_aspect, g4.lobule_hang_below_otobasion_mm, g4.lobule_height_below_intertragic_mm, g4.lobule_cheek_clearance_mm, g4.concha_depth_mm, g4.scapha_depth_mm, g4.tragus_proj_mm, g4.failures);
    if !g4.passed { all_fails.push(format!("D6_g4_ear: {:?}", g4.failures)); }

    // 7. Gate G3-CPU 3D Mouth/Tongue/Lip-Flare
    let (throat_mm, tongue_mm, lip_flare_mm) = measure_oral_3d_geometry(&ir, &shout);
    println!("POS[7] G3-CPU oral: throat={throat_mm:.2} tongue={tongue_mm:.2} flare={lip_flare_mm:.2}");
    if !(throat_mm >= 40.0 && tongue_mm >= 18.0 && lip_flare_mm <= 7.5) { all_fails.push(format!("D7_g3_cpu: th={throat_mm:.2} tg={tongue_mm:.2} fl={lip_flare_mm:.2}")); }

    // 8. Gate G7-CPU Volumetric Hair Cards
    let hair = audit_hair_card_planks(&ir, rest, &HairCardPlankConfig::sight_next_volumetric());
    println!("POS[8] G7-CPU hair: pass={} n={} max_w={:.2} p95_w={:.2} root={:.2} p90={:.2} max_l={:.2} curve={:.1} sil={:.4} fails={:?}", hair.passed, hair.card_count, hair.max_card_width_mm, hair.p95_card_width_mm, hair.max_root_anchor_float_mm, hair.p90_tip_loft_mm, hair.max_tip_loft_mm, hair.mean_cross_section_curve_deg, hair.silhouette_strand_breakup, hair.failures);
    if !hair.passed { all_fails.push(format!("D8_hair_cpu: {:?}", hair.failures)); }

    // Live Vulkan Optical Gates (G7 Specular Craft, G2-opt Catchlight, G3 Oral Depth/Tongue)
    if specula_gpu::is_available() {
        let _g = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let lm: BTreeMap<String, [f32; 3]> = ir.sockets.iter().map(|s| (s.name.clone(), resolve_socket_world(&ir, s).0)).collect();
        let (stom, eye_l) = (lm.get("head.mouth.stomion").copied().unwrap_or([0.0, 1.59, 0.085]), lm.get("head.eye_l.pupil").copied().unwrap_or([0.032, 1.645, 0.082]));
        let srv = spawn_server();
        let mut c = Client::new(srv.port, false, Duration::from_secs(240));
        c.connect("sn_pos").expect("connect");
        call_ok(&mut c, "agent_hello", Json::obj([("name", Json::from("sn_pos")), ("role", Json::from("builder"))]));
        call_ok(&mut c, "tools_activate", j(r#"{"tools":["anim","trace"],"schemas":false}"#));
        call_ok(&mut c, "time_control", j(r#"{"action":"pause"}"#));
        call_ok(&mut c, "world_env", j(STUDIO_KEY_ENV));
        call_ok(&mut c, "model_build", j(r#"{"recipe":"recipes/spearman.json"}"#));
        call_ok(&mut c, "world_spawn", j(r#"{"name":"hero","shape":"model","recipe":"recipes/spearman.json","position":[0,0,0]}"#));

        let ((pw, ph), p_eye, p_tgt, p_fov) = ((320u32, 320u32), [0.14, 1.685, 0.65], [0.0, 1.645, 0.04], 25.0);
        let (p_dids, p_depth, p_inv, cls_map) = rasterize_masks(&ir, rest, p_eye, p_tgt, p_fov, pw, ph);
        let (k_nrm, k_orm, k_spc) = (capture_form(&mut c, p_eye, p_tgt, p_fov, pw, ph, Some("normals")), capture_form(&mut c, p_eye, p_tgt, p_fov, pw, ph, Some("orm")), capture_form(&mut c, p_eye, p_tgt, p_fov, pw, ph, Some("specular")));
        call_ok(&mut c, "world_env", j(GRAZING_RIM_ENV));
        let (g_nrm, g_orm, g_spc) = (capture_form(&mut c, p_eye, p_tgt, p_fov, pw, ph, Some("normals")), capture_form(&mut c, p_eye, p_tgt, p_fov, pw, ph, Some("orm")), capture_form(&mut c, p_eye, p_tgt, p_fov, pw, ph, Some("specular")));
        let sc = audit_specular_craft_multi(&[
            SpecularCraftFrame { label: "key", width: pw, height: ph, specular_rgba: &k_spc, orm_rgba: &k_orm, normals_rgba: &k_nrm, depth: &p_depth, draw_ids: &p_dids, inv_view_proj: p_inv },
            SpecularCraftFrame { label: "grazing", width: pw, height: ph, specular_rgba: &g_spc, orm_rgba: &g_orm, normals_rgba: &g_nrm, depth: &p_depth, draw_ids: &p_dids, inv_view_proj: p_inv },
        ], &cls_map, &SpecularCraftConfig { require_skin: true, require_hair: true, ..Default::default() });
        println!("POS[8-VK] G7 spec: pass={} skin_px={} skin_r={:?} sp95={:?} hair_px={} hair_r={:?} aniso={:?} brd_r={:?} fib={} fmax={:.3} fails={:?}", sc.passed, sc.skin_px, sc.skin_roughness_median, sc.skin_spec_p95, sc.hair_px, sc.hair_roughness_median, sc.hair_aniso_ribbon_contrast, sc.beard_roughness_median, sc.fibrous_flare_px, sc.fibrous_spec_max, sc.failures);
        if !sc.passed { all_fails.push(format!("D8_vk_spec: {:?}", sc.failures)); }

        call_ok(&mut c, "world_env", j(STUDIO_KEY_ENV));
        let ((ew, eh), e_eye, e_tgt, e_fov) = ((256u32, 256u32), [f64::from(eye_l[0]) + 0.008, f64::from(eye_l[1]) + 0.002, f64::from(eye_l[2]) + 0.16], [f64::from(eye_l[0]), f64::from(eye_l[1]), f64::from(eye_l[2])], 22.0);
        let (e_dids, e_depth, _, e_cls) = rasterize_masks(&ir, rest, e_eye, e_tgt, e_fov, ew, eh);
        let eye_ids: Vec<u32> = e_cls.iter().filter_map(|(&d, &cl)| cl.is_eye_or_cornea().then_some(d)).collect();
        let (e_pbr, e_alb, e_spc) = (capture_form(&mut c, e_eye, e_tgt, e_fov, ew, eh, None), capture_form(&mut c, e_eye, e_tgt, e_fov, ew, eh, Some("albedo")), capture_form(&mut c, e_eye, e_tgt, e_fov, ew, eh, Some("specular")));
        let c8 = audit_corneal_catchlight_v8(ew, eh, &e_pbr, &e_alb, Some(&e_spc), &e_dids, &e_depth, &CornealCatchlightConfig::sight_next(eye_ids));
        println!("POS[5-VK] G2-opt catchlight: pass={} pup={} peak={:?} clus={} asp={:.2} r={:.2} fails={:?}", c8.passed, c8.pupil_px, c8.specular_peak, c8.catchlight_cluster_px, c8.catchlight_cluster_aspect, c8.catchlight_center_dist_ratio, c8.failures);
        if !c8.passed { all_fails.push(format!("D5_vk_catchlight: {:?}", c8.failures)); }

        call_ok(&mut c, "anim_expression", Json::obj([("path", Json::from("/hero")), ("preset", Json::from("angry")), ("intensity", Json::from(1.0)), ("asymmetry", Json::from(0.0)), ("micro_life", Json::Bool(false)), ("blend_s", Json::from(0.0)), ("au_overrides", j(SHOUT_AUS))]));
        let ((mw, mh), m_eye, m_tgt, m_fov) = ((320u32, 320u32), [f64::from(stom[0]), f64::from(stom[1]) - 0.014, f64::from(stom[2]) + 0.23], [f64::from(stom[0]), f64::from(stom[1]) - 0.012, f64::from(stom[2]) - 0.04], 22.0);
        let (m_dids, m_depth, m_inv, m_cls) = rasterize_masks(&ir, &shout, m_eye, m_tgt, m_fov, mw, mh);
        let (m_pbr, m_nrm, m_orm) = (capture_form(&mut c, m_eye, m_tgt, m_fov, mw, mh, None), capture_form(&mut c, m_eye, m_tgt, m_fov, mw, mh, Some("normals")), capture_form(&mut c, m_eye, m_tgt, m_fov, mw, mh, Some("orm")));
        let o_cfg = OralDepthTongueConfig {
            teeth_ids: m_cls.iter().filter_map(|(&d, &cl)| cl.is_teeth().then_some(d)).collect(),
            tongue_ids: m_cls.iter().filter_map(|(&d, &cl)| cl.is_mouth_tongue().then_some(d)).collect(),
            oral_cavity_ids: m_cls.iter().filter_map(|(&d, &cl)| cl.is_oral_cavity().then_some(d)).collect(),
            expr_lip_flare_over_teeth_mm: Some(lip_flare_mm), ..Default::default()
        };
        let g3 = audit_oral_depth_and_tongue(mw, mh, &m_pbr, &m_nrm, &m_orm, &m_dids, &m_depth, &m_inv, &o_cfg);
        println!("POS[7-VK] G3 oral: pass={} px={} th={:.2} tg_d={:.2} tg_r={:.3} tg_l={:.1} tg_ns={:.3} spr={:.1} wall_l={:.1} muc_r={:.3} fl={:.2} fails={:?}", g3.passed, g3.open_mouth_px, g3.incisor_to_throat_depth_mm, g3.teeth_to_tongue_depth_mm, g3.tongue_area_ratio, g3.tongue_mean_luma, g3.tongue_normal_std, g3.oral_luma_spread, g3.oral_wall_mean_luma, g3.mucosa_roughness_median, lip_flare_mm, g3.failures);
        if !g3.passed { all_fails.push(format!("D7_vk_oral: {:?}", g3.failures)); }

        let gpu_val = call_ok(&mut c, "trace_incidents", j(r#"{"code":"gpu.validation"}"#)).get("matched").and_then(Json::as_u64).unwrap_or(99);
        if gpu_val != 0 { all_fails.push(format!("gpu.validation == {gpu_val}")); }
        c.close();
    } else {
        eprintln!("SKIPPED live Vulkan optical positive gates: no GPU");
    }
    assert!(all_fails.is_empty(), "Overhauled Spearman Sight Next 8/8 positive proof had failures:\n{}", all_fails.join("\n"));
}
