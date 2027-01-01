//! Shared recipes, SE(3)/scale/mirror transforms, topology checks, and Live-Vulkan helpers
//! for `e2e_chaos_stress.rs` (`<= 400` code LOC, zero third-party crates).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{atomic::{AtomicU64, Ordering}, mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use specula::{launch_client::Client, sight::Camera};
use specula_anim::{facial::{preset_au, solve_blendshape_weights, viseme_to_au, Au, AuState, FaceBones, Viseme}, interact::{solve_scene, GripKind, HandSide, InteractActor, InteractionContract}, math::{qfrom_cols, qmul, qnorm, Affine}, secondary::WindField, Skeleton};
use specula_asset_ir::{AssetIR, HandleKind, SkinWeightsIR, SubmeshIR};
use specula_core::{dmath, math::{Vec3, Vec4}, png, Json};
use specula_model::{math3, recipe::{build_recipe_uncached, build_with_cache, BuildParams, Recipe, StageCache}, Model, ModelLandmark, Style};
use specula_sight::{audit_corneal_catchlight_v8, audit_oral_depth_and_tongue, audit_specular_craft_multi, geom::{resolve_socket_world, skin_positions_live}, passes::semantic_optical::{classify_part, SemanticClass}, Canvas, ContactPartMesh, CornealCatchlightConfig, HandProportionsInput, OralDepthTongueConfig, SpecularCraftConfig, SpecularCraftFrame};

pub static GPU_LOCK: Mutex<()> = Mutex::new(());
static SRV_SEQ: AtomicU64 = AtomicU64::new(0);

pub const CHAOS_STYLE: &str = r##"{"style":"chaos_stress","materials":{"skin_warrior":{"color":"#b3907c","roughness":0.68,"specular":0.26,"micro_detail":{"preset":"skin","size":64,"seed":29},"skin":{"preset":"fitzpatrick_3","scatter_strength":0.45,"dual_spec_lobe":0.22}},"skin_ebony":{"color":"#442b20","roughness":0.62,"specular":0.28,"micro_detail":{"preset":"skin","size":64,"seed":31},"skin":{"preset":"fitzpatrick_6","scatter_strength":0.35,"dual_spec_lobe":0.26}},"skin_alabaster":{"color":"#ecd5c5","roughness":0.66,"specular":0.24,"micro_detail":{"preset":"skin","size":64,"seed":37},"skin":{"preset":"fitzpatrick_1","scatter_strength":0.50,"dual_spec_lobe":0.20}},"skin_nomad":{"color":"#9d7558","roughness":0.72,"specular":0.22,"micro_detail":{"preset":"skin","size":64,"seed":41},"skin":{"preset":"fitzpatrick_4","scatter_strength":0.40,"dual_spec_lobe":0.18}},"hair_dark":{"color":"#211610","roughness":0.38,"specular":0.14,"hair":{"sheen":0.52,"anisotropy":0.74,"eumelanin":0.55,"pheomelanin":0.08}},"beard_dark":{"color":"#231711","roughness":0.76,"specular":0.12,"hair":{"sheen":0.14,"anisotropy":0.70,"eumelanin":0.50,"pheomelanin":0.10}},"hair_copper":{"color":"#8d3316","roughness":0.36,"specular":0.16,"hair":{"sheen":0.56,"anisotropy":0.76,"eumelanin":0.35,"pheomelanin":0.85}},"beard_copper":{"color":"#852f14","roughness":0.74,"specular":0.12,"hair":{"sheen":0.16,"anisotropy":0.70,"eumelanin":0.38,"pheomelanin":0.80}},"hair_blonde":{"color":"#d6b266","roughness":0.38,"specular":0.18,"hair":{"sheen":0.54,"anisotropy":0.74,"eumelanin":0.18,"pheomelanin":0.42}},"hair_silver":{"color":"#c7c3bc","roughness":0.42,"specular":0.14,"hair":{"sheen":0.45,"anisotropy":0.70,"eumelanin":0.08,"pheomelanin":0.04}},"beard_silver":{"color":"#bfbbb3","roughness":0.76,"specular":0.12,"hair":{"sheen":0.15,"anisotropy":0.68,"eumelanin":0.09,"pheomelanin":0.04}},"linen_loincloth":{"color":"#b6a284","roughness":0.92,"specular":0.06},"acrobat_belt":{"color":"#4b2434","roughness":0.82,"specular":0.10},"nomad_cloth":{"color":"#7f684c","roughness":0.90,"specular":0.08},"golem_stone":{"color":"#6d6a64","roughness":0.84,"specular":0.16},"golem_bronze":{"color":"#9c7848","roughness":0.36,"metallic":0.78,"specular":0.64}}}"##;
pub const STUDIO_KEY_ENV: &str = r##"{"sun_direction":[-0.64,0.56,0.52],"sun_color":"#fff0da","sun_intensity":1.82,"ambient_color":"#9ab0cc","ambient_intensity":0.28,"background":"#242933","exposure":0.95,"tonemap":true,"fxaa":true,"shadow":{"enabled":true}}"##;
// Harsh 82-deg grazing rim light (`acos(-0.139) ~= 98 deg` backlit / `82 deg` off grazing tangent).
pub const GRAZING_82_ENV: &str = r##"{"sun_direction":[0.968,0.206,-0.139],"sun_color":"#fff2dc","sun_intensity":2.42,"ambient_color":"#8ea4c0","ambient_intensity":0.20,"background":"#1e232c","exposure":0.95,"tonemap":true,"fxaa":true,"shadow":{"enabled":true}}"##;
pub const SPEARMAN_SHOUT_AUS: &str = r#"{"au4":1.0,"au5":0.0,"au7":0.85,"au9":0.55,"au17":0.55,"au23":0.0,"au24":0.0,"au10":1.0,"au16":1.0,"au20":0.95,"au25":1.0,"au26":0.75,"au27":1.0}"#;
pub const VALKOR_ROAR_AUS: &str = r#"{"au4":1.0,"au7":0.75,"au9":0.80,"au10":0.70,"au16":0.90,"au20":0.85,"au23":0.0,"au24":0.0,"au25":1.0,"au26":1.0,"au27":0.80}"#;
pub const LYRA_EXPR_AUS: &str = r#"{"au6":0.60,"au12":0.85,"au18":0.45,"au22":0.85,"au25":0.35,"au26":0.55,"au45":1.0}"#;

pub fn spearman_recipe() -> String {
    r##"{"recipe":1,"name":"ancient_spearman_ref","lods":[],"rig":{"homo":{"sex":"male","stature":1.80,"build":-0.10,"age":20,"traits":{"shoulders":0.90,"chest":1.15,"waist":-1.35,"hips":-0.75,"biceps":1.15,"neck":0.85,"thighs":0.95,"calves":0.95},"overrides":{"torso_waist":0.91,"torso_hips":0.92,"eye.spacing":0.064,"eye.opening":0.0288,"eye.height":0.0104,"eye.tilt":3.5,"nose.length":0.054,"nose.projection":0.0160,"nose.breadth":0.035,"nose.root":0.014,"mouth.breadth":0.052,"mouth.red_upper":0.0095,"mouth.red_lower":0.0120,"mouth.upper_protrusion":0.0067,"mouth.lower_protrusion":0.0030,"mouth.sulcus_depth":0.0052,"jaw.breadth":0.114,"brow.ridge":0.009,"brow.length":0.0442,"cheek.prominence":0.013,"ear.length":0.0642,"ear.tilt":15.0,"ear.protrusion":0.018,"iris_ratio":0.475},"expressions_full":true,"hands":true}},"parts":[{"name":"body","material":"skin_warrior","shape":{"op":"homo_body","sex":"male","stature":1.80,"build":-0.10,"age":20,"traits":{"shoulders":0.90,"chest":1.15,"waist":-1.35,"hips":-0.75,"biceps":1.15,"neck":0.85,"thighs":0.95,"calves":0.95},"overrides":{"torso_waist":0.91,"torso_hips":0.92,"eye.spacing":0.064,"eye.opening":0.0288,"eye.height":0.0104,"eye.tilt":3.5,"nose.length":0.054,"nose.projection":0.0160,"nose.breadth":0.035,"nose.root":0.014,"mouth.breadth":0.052,"mouth.red_upper":0.0095,"mouth.red_lower":0.0120,"mouth.upper_protrusion":0.0067,"mouth.lower_protrusion":0.0030,"mouth.sulcus_depth":0.0052,"jaw.breadth":0.114,"brow.ridge":0.009,"brow.length":0.0442,"cheek.prominence":0.013,"ear.length":0.0642,"ear.tilt":15.0,"ear.protrusion":0.018,"iris_ratio":0.475},"subdiv":1,"head_detail":true,"muscle":0.95,"stubble":0.72,"expressions_full":true,"hands":true,"colors":{"skin":"#b3907c","lip":"#916658","iris":"#3c2616"},"surface_tier":"atlas","atlas_size":512}},{"name":"hair","material":"hair_dark","shape":{"op":"pilus","host":"body","style":"short_crop","cards":true,"length":0.055,"curl":"II","density":1.35,"volume":1.05,"eumelanin":2.45,"pheomelanin":0.12,"lod":0,"seed":41}},{"name":"beard","material":"beard_dark","shape":{"op":"pilus","host":"body","style":"full_beard","cards":true,"length":0.044,"curl":"III","density":1.35,"volume":1.02,"eumelanin":2.35,"pheomelanin":0.13,"lod":0,"seed":43}},{"name":"brows","material":"hair_dark","shape":{"op":"pilus","host":"body","style":"brows","cards":true,"density":1.35,"volume":1.25,"eumelanin":2.45,"lod":0,"seed":47}},{"name":"lashes","material":"hair_dark","shape":{"op":"pilus","host":"body","style":"lashes","eumelanin":3.4,"lod":0,"seed":53}},{"name":"loincloth","material":"linen_loincloth","shape":{"op":"garment","preset":"loincloth","host":"body","hem":0.46,"ease_m":0.005,"fabric":"linen","trim_color":"#54361d","chains":true}}]}"##.to_owned()
}

/// Chaos Model 1 — "Valkor the Giant": 2.08 m via ANSUR II max 1.99 m + rigid finish scale `1.045226`.
pub fn valkor_recipe() -> String {
    r##"{"recipe":1,"name":"valkor_the_giant","lods":[],"rig":{"homo":{"sex":"male","stature":1.99,"build":0.85,"age":28,"traits":{"shoulders":1.35,"chest":1.35,"thighs":1.25},"expressions_full":true,"hands":true}},"parts":[{"name":"body","material":"skin_ebony","shape":{"op":"homo_body","sex":"male","stature":1.99,"build":0.85,"age":28,"traits":{"shoulders":1.35,"chest":1.35,"thighs":1.25},"subdiv":1,"head_detail":true,"muscle":1.0,"stubble":0.55,"expressions_full":true,"hands":true,"colors":{"skin":"#442b20","lip":"#4a2c24","iris":"#2e1b10"},"surface_tier":"atlas","atlas_size":512}},{"name":"hair","material":"hair_copper","shape":{"op":"pilus","host":"body","style":"short_crop","cards":true,"length":0.060,"curl":"II","density":1.30,"volume":1.08,"eumelanin":0.45,"pheomelanin":2.10,"lod":0,"seed":17}},{"name":"beard","material":"beard_copper","shape":{"op":"pilus","host":"body","style":"full_beard","cards":true,"length":0.052,"curl":"III","density":1.30,"volume":1.05,"eumelanin":0.48,"pheomelanin":1.95,"lod":0,"seed":117}},{"name":"brows","material":"hair_copper","shape":{"op":"pilus","host":"body","style":"brows","cards":true,"density":1.30,"volume":1.20,"eumelanin":0.55,"pheomelanin":1.80,"lod":0,"seed":127}},{"name":"lashes","material":"hair_dark","shape":{"op":"pilus","host":"body","style":"lashes","eumelanin":3.2,"lod":0,"seed":137}},{"name":"loincloth","material":"linen_loincloth","shape":{"op":"garment","preset":"loincloth","host":"body","hem":0.48,"ease_m":0.006,"fabric":"linen","trim_color":"#6e3318","chains":true}}],"finish":[{"op":"scale","by":[1.045226,1.045226,1.045226]}]}"##.to_owned()
}

/// Chaos Model 2 — "Lyra the Acrobat": petite 1.54 m female, ultra-slender, alabaster, golden layered hair.
pub fn lyra_recipe() -> String {
    r##"{"recipe":1,"name":"lyra_the_acrobat","lods":[],"rig":{"homo":{"sex":"female","stature":1.54,"build":-0.75,"age":23,"traits":{"shoulders":-0.45,"waist":-0.80},"expressions_full":true,"hands":true}},"parts":[{"name":"body","material":"skin_alabaster","shape":{"op":"homo_body","sex":"female","stature":1.54,"build":-0.75,"age":23,"traits":{"shoulders":-0.45,"waist":-0.80},"subdiv":1,"head_detail":true,"muscle":0.25,"expressions_full":true,"hands":true,"colors":{"skin":"#ecd5c5","lip":"#b4736c","iris":"#4a7396"},"surface_tier":"atlas","atlas_size":512}},{"name":"hair","material":"hair_blonde","shape":{"op":"pilus","host":"body","style":"shoulder_layered","cards":true,"length":0.16,"curl":"II","density":1.25,"volume":1.05,"eumelanin":0.25,"pheomelanin":0.65,"lod":0,"seed":42}},{"name":"brows","material":"hair_blonde","shape":{"op":"pilus","host":"body","style":"brows","cards":true,"density":1.15,"volume":0.95,"eumelanin":0.40,"pheomelanin":0.55,"lod":0,"seed":48}},{"name":"lashes","material":"hair_dark","shape":{"op":"pilus","host":"body","style":"lashes","eumelanin":3.0,"lod":0,"seed":54}},{"name":"belt","material":"acrobat_belt","shape":{"op":"garment","preset":"belt","host":"body","ease_m":0.008,"color":"acrobat_belt"}}]}"##.to_owned()
}

/// Elderly Desert Nomad (male, weathered tan skin, white-grey hair/beard).
pub fn nomad_recipe(v: u32, subdiv: u32, atlas: u32) -> String {
    let (st, bd, hs, bs, be, sm) = (if v < 4 { 1.72 } else { 1.78 }, if v < 4 { -0.45 } else { -0.15 }, 301 + v * 13, 311 + v * 17, 0.008 + (v % 5) as f32 * 0.003, if v.is_multiple_of(2) { "skin_nomad" } else { "skin_warrior" });
    format!(r##"{{"recipe":1,"name":"desert_nomad_v{v}","lods":[],"rig":{{"homo":{{"sex":"male","stature":{st:.2},"build":{bd:.2},"age":57,"expressions_full":true,"hands":true}}}},"parts":[{{"name":"body","material":"{sm}","shape":{{"op":"homo_body","sex":"male","stature":{st:.2},"build":{bd:.2},"age":57,"subdiv":{subdiv},"head_detail":true,"muscle":0.60,"stubble":0.65,"expressions_full":true,"hands":true,"colors":{{"skin":"#9d7558","lip":"#7d5648","iris":"#3e2b1d"}},"surface_tier":"atlas","atlas_size":{atlas}}}}},{{"name":"hair","material":"hair_silver","shape":{{"op":"pilus","host":"body","style":"short_crop","cards":true,"length":0.058,"curl":"II","density":1.20,"volume":1.02,"eumelanin":0.12,"pheomelanin":0.05,"lod":0,"seed":{hs}}}}},{{"name":"beard","material":"beard_silver","shape":{{"op":"pilus","host":"body","style":"full_beard","cards":true,"length":0.054,"curl":"III","density":1.25,"volume":1.04,"eumelanin":0.14,"pheomelanin":0.05,"lod":0,"seed":{bs}}}}},{{"name":"brows","material":"hair_silver","shape":{{"op":"pilus","host":"body","style":"brows","cards":true,"density":1.25,"volume":1.15,"eumelanin":0.16,"lod":0,"seed":347}}}},{{"name":"lashes","material":"hair_dark","shape":{{"op":"pilus","host":"body","style":"lashes","eumelanin":2.2,"lod":0,"seed":353}}}},{{"name":"belt","material":"nomad_cloth","shape":{{"op":"garment","preset":"belt","host":"body","ease_m":{be:.3},"color":"nomad_cloth"}}}}]}}"##)
}

/// Multi-part Armored Stone/Bronze Golem prop for solver & cache pressure tests.
pub fn golem_recipe(v: u32) -> String {
    let (tw, ph) = (0.56 + (v % 4) as f32 * 0.04, 0.42 + (v % 3) as f32 * 0.03);
    format!(r##"{{"recipe":1,"name":"stone_bronze_golem_v{v}","lods":[],"smooth_angle":28,"params":{{"torso_w":{{"default":{tw:.2},"min":0.40,"max":0.88}},"helm_y":{{"default":1.18,"min":0.95,"max":1.40}},"pauldron_r":{{"default":0.18,"min":0.10,"max":0.30}}}},"parts":[{{"name":"plinth_legs","material":"golem_stone","shape":{{"op":"box","size":[0.52,0.58,0.38],"bevel":0.025}}}},{{"name":"stone_torso","material":"golem_stone","shape":{{"op":"box","size":["torso_w",{ph:.2},0.42],"bevel":0.03}},"ops":[{{"op":"move","by":[0.0,0.58,0.0]}}]}},{{"name":"bronze_helm","material":"golem_bronze","shape":{{"op":"cylinder","radius":0.16,"height":0.28,"sides":20}},"ops":[{{"op":"move","by":[0.0,"helm_y",0.0]}}]}},{{"name":"pauldron_l","material":"golem_bronze","shape":{{"op":"sphere","radius":"pauldron_r","subdivisions":3}},"ops":[{{"op":"move","by":[0.36,0.92,0.0]}}]}},{{"name":"pauldron_r","material":"golem_bronze","shape":{{"op":"sphere","radius":"pauldron_r","subdivisions":3}},"ops":[{{"op":"move","by":[-0.36,0.92,0.0]}}]}}]}}"##)
}

pub fn build_character(recipe: &str, style: &Style, cache: &StageCache) -> (Model, Skeleton, AssetIR) {
    let built = build_with_cache(recipe, &BuildParams::new(style), cache).expect("build character");
    let skel = Skeleton::from_rig(built.rig.as_ref().expect("rig")).expect("skel");
    let ir = AssetIR::from_specula_model(&built, Some(&skel)).expect("ir");
    (built, skel, ir)
}

pub struct TopoAudit {
    pub vert_count: usize, pub tri_count: usize, pub height_m: f32, pub nan_inf_verts: usize,
    pub solid_open_edges: usize, pub solid_non_manifold_edges: usize, pub hash_deterministic: bool, pub model_hash: u64,
}

pub fn audit_model_topology_and_determinism(model: &Model, ir: &AssetIR, recipe: &str, style: &Style) -> TopoAudit {
    let lod0 = model.lods.first().expect("lod0");
    lod0.validate().expect("MeshData::validate failed");
    let nan_inf = lod0.positions.iter().chain(&lod0.normals).filter(|v| !v.iter().all(|c| c.is_finite())).count();
    let b = lod0.bounds();
    assert!(b.min.iter().chain(&b.max).all(|c| c.is_finite()) && b.max[1] > b.min[1], "bad bounds: {b:?}");
    let tris = ir.geometry.indices.as_chunks::<3>().0;
    let qkey = |p: [f32; 3]| [dmath::round_f64(f64::from(p[0]) * 1e4) as i64, dmath::round_f64(f64::from(p[1]) * 1e4) as i64, dmath::round_f64(f64::from(p[2]) * 1e4) as i64];
    let (mut qmap, mut v2w) = (BTreeMap::<[i64; 3], usize>::new(), vec![None; ir.geometry.positions.len()]);
    for (i, &p) in ir.geometry.positions.iter().enumerate() {
        if p.iter().all(|c| c.is_finite()) { let next = qmap.len(); v2w[i] = Some(*qmap.entry(qkey(p)).or_insert(next)); }
    }
    let mut edges: BTreeMap<(usize, usize), u32> = BTreeMap::new();
    for sm in &ir.geometry.submeshes {
        let cls = classify_part(&sm.name, ir.materials.get(sm.material_index).map_or("", |m| m.name.as_str()));
        if !matches!(cls, SemanticClass::Skin | SemanticClass::OralCavity) { continue; }
        let (s, e) = (((sm.first_index as usize) / 3).min(tris.len()), (((sm.first_index + sm.index_count) as usize) / 3).min(tris.len()));
        for &t in &tris[s..e] {
            let (Some(a), Some(b), Some(c)) = (v2w[t[0] as usize], v2w[t[1] as usize], v2w[t[2] as usize]) else { continue };
            for (u, v) in [(a, b), (b, c), (c, a)] { if u != v { *edges.entry(if u < v { (u, v) } else { (v, u) }).or_insert(0) += 1; } }
        }
    }
    let uncached = build_recipe_uncached(&Recipe::parse(recipe, style).expect("parse"), &BuildParams::new(style)).expect("uncached");
    TopoAudit {
        vert_count: lod0.positions.len(), tri_count: lod0.triangle_count(), height_m: b.max[1] - b.min[1], nan_inf_verts: nan_inf,
        solid_open_edges: edges.values().filter(|&&c| c == 1).count(), solid_non_manifold_edges: edges.values().filter(|&&c| c > 2).count(),
        hash_deterministic: uncached.hash == model.hash, model_hash: model.hash,
    }
}

pub fn eval_and_skin(ir: &AssetIR, lib: &specula_model::morph::BlendshapeLibrary, skel: &Skeleton, wmap: &BTreeMap<String, f32>, mb: &[Affine]) -> Vec<[f32; 3]> {
    let (mut morphed, mut nrms) = (ir.clone(), ir.geometry.normals.clone());
    lib.eval_library_cpu(wmap, &mut morphed.geometry.positions, Some(&mut nrms));
    morphed.geometry.normals = nrms;
    let mut skin = Vec::with_capacity(skel.len());
    skel.skin_matrices(mb, &mut skin);
    skin_positions_live(&morphed, &skin.iter().map(Affine::to_cols_array).collect::<Vec<_>>(), Affine::IDENTITY.to_cols_array())
}

pub fn pose_au_state(ir: &AssetIR, lib: &specula_model::morph::BlendshapeLibrary, skel: &Skeleton, st: &AuState) -> Vec<[f32; 3]> {
    let (mut deltas, mut pose, mut mb) = (Vec::new(), skel.rest_pose(), Vec::with_capacity(skel.len()));
    FaceBones::of(skel).solve_hybrid(st, None, &mut deltas);
    FaceBones::apply_to_pose(&deltas, &mut pose);
    skel.model_space(&pose, &mut mb);
    eval_and_skin(ir, lib, skel, &solve_blendshape_weights(st, [0.0; 2], [0.0; 2]).to_weight_map(1e-4), &mb)
}

pub fn make_au_state(base_preset: Option<&str>, viseme: Option<Viseme>, aus: &[(Au, f32)]) -> AuState {
    let mut st = match (base_preset, viseme) {
        (Some(p), _) => preset_au(p).expect("preset"),
        (None, Some(v)) => viseme_to_au(v, 1.0),
        _ => AuState::zero(),
    };
    for &(au, v) in aus { st.set(au, v); }
    st.clamp_all();
    st
}

pub fn pose_grip_r(ir: &AssetIR, lib: &specula_model::morph::BlendshapeLibrary, skel: &Skeleton, landmarks: &[ModelLandmark], radius_m: f32) -> Vec<[f32; 3]> {
    let prop_lms = [ModelLandmark { name: "prop.grip".into(), bone_idx: None, pos: [0.0; 3], frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], radius_m }];
    let grip = [InteractionContract::Grip { hand: HandSide::Right, target_entity: 2, target_landmark: "prop.grip".into(), grip_kind: GripKind::Power, grip_shape: None, grip_radius_m: radius_m, thumb_oppose: true, pole_hint: None }];
    let hy = ir.skeleton.as_ref().and_then(|s| s.find("hand_r").map(|i| s.world_transforms()[i].t[1])).unwrap_or(0.95);
    let mut actors = [
        InteractActor { entity_id: 1, world_transform: Affine::IDENTITY, skeleton: Some(skel), base_pose: Some(skel.rest_pose()), landmarks, parent_socket: None, interactions: &grip, facial: None, time_s: 0.0, lip_flap: 0.0, secondary: None, wind: WindField::calm(), secondary_dt_s: 0.0 },
        InteractActor { entity_id: 2, world_transform: Affine::translate([-0.24, hy + 0.14, 0.30]), skeleton: None, base_pose: None, landmarks: &prop_lms, parent_socket: None, interactions: &[], facial: None, time_s: 0.0, lip_flap: 0.0, secondary: None, wind: WindField::calm(), secondary_dt_s: 0.0 },
    ];
    let actor = &solve_scene(&mut actors).actors[&1];
    assert!(actor.grips[0].has_hand_bones && !actor.grips[0].missing_target, "grip solve failed (r={radius_m})");
    eval_and_skin(ir, lib, skel, &solve_blendshape_weights(&AuState::zero(), [0.0, 1.0], [0.0, 1.0]).to_weight_map(1e-4), &actor.model_bones)
}

pub fn euler_rot_mat(deg: [f32; 3]) -> [[f32; 3]; 3] {
    let ((sx, cx), (sy, cy), (sz, cz)) = (dmath::sin_cos(deg[0].to_radians()), dmath::sin_cos(deg[1].to_radians()), dmath::sin_cos(deg[2].to_radians()));
    [[cz * cy, cz * sy * sx - sz * cx, cz * sy * cx + sz * sx], [sz * cy, sz * sy * sx + cz * cx, sz * sy * cx - cz * sx], [-sy, cy * sx, cy * cx]]
}
pub fn mat3_mul_v(m: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] { [m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2], m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2], m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2]] }
pub fn xform_pt(p: [f32; 3], rot: &[[f32; 3]; 3], trans: [f32; 3], s: f32, mir: bool) -> [f32; 3] { math3::add(mat3_mul_v(rot, [if mir { -p[0] } else { p[0] } * s, p[1] * s, p[2] * s]), trans) }
pub fn xform_nrm(n: [f32; 3], rot: &[[f32; 3]; 3], mir: bool) -> [f32; 3] { math3::normalize(mat3_mul_v(rot, [if mir { -n[0] } else { n[0] }, n[1], n[2]])) }

pub fn transform_asset_ir(ir: &AssetIR, rot: &[[f32; 3]; 3], trans: [f32; 3], s: f32, mir: bool) -> AssetIR {
    let mut out = ir.clone();
    for p in &mut out.geometry.positions { *p = xform_pt(*p, rot, trans, s, mir); }
    for n in &mut out.geometry.normals { *n = xform_nrm(*n, rot, mir); }
    if mir { for tri in out.geometry.indices.as_chunks_mut::<3>().0 { tri.swap(1, 2); } }
    let q_rot = qfrom_cols([
        [rot[0][0], rot[1][0], rot[2][0]],
        [rot[0][1], rot[1][1], rot[2][1]],
        [rot[0][2], rot[1][2], rot[2][2]],
    ]);
    if let Some(sk) = out.skeleton.as_mut() {
        for j in &mut sk.joints {
            if mir {
                j.bind_translation[0] = -j.bind_translation[0];
                j.bind_rotation = [j.bind_rotation[0], -j.bind_rotation[1], -j.bind_rotation[2], j.bind_rotation[3]];
            }
            if j.parent.is_none() {
                let scaled = [j.bind_translation[0] * s, j.bind_translation[1] * s, j.bind_translation[2] * s];
                j.bind_translation = math3::add(mat3_mul_v(rot, scaled), trans);
                j.bind_rotation = qnorm(qmul(q_rot, j.bind_rotation));
                j.bind_scale = [j.bind_scale[0] * s, j.bind_scale[1] * s, j.bind_scale[2] * s];
            }
            if let Some(th) = j.tail_hint.as_mut() { *th = xform_pt(*th, rot, trans, s, mir); }
        }
    }
    for sock in &mut out.sockets {
        if mir {
            sock.position[0] = -sock.position[0];
            sock.rotation = [sock.rotation[0], -sock.rotation[1], -sock.rotation[2], sock.rotation[3]];
        }
        if sock.parent_joint.is_none() {
            let scaled = [sock.position[0] * s, sock.position[1] * s, sock.position[2] * s];
            sock.position = math3::add(mat3_mul_v(rot, scaled), trans);
            sock.rotation = qnorm(qmul(q_rot, sock.rotation));
            sock.scale = [sock.scale[0] * s, sock.scale[1] * s, sock.scale[2] * s];
        }
        sock.radius_m *= s;
    }
    out
}

pub type HandBones = (Vec<String>, Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[u16; 4]>, Vec<[f32; 4]>);

pub fn extract_bone_heads_tails(ir: &AssetIR, rot: &[[f32; 3]; 3], trans: [f32; 3], s: f32, mir: bool) -> HandBones {
    let sk = ir.skeleton.as_ref().expect("skel");
    let worlds = sk.world_transforms();
    let names = sk.joints.iter().map(|j| j.name.clone()).collect();
    let heads = worlds.iter().map(|w| xform_pt(w.t, rot, trans, s, mir)).collect();
    let tails = sk.joints.iter().enumerate().map(|(i, j)| xform_pt(j.tail_hint.unwrap_or(worlds[i].t), rot, trans, s, mir)).collect();
    let (sj, sw) = match ir.geometry.skin.as_ref() {
        Some(SkinWeightsIR::Four { joints, weights }) => (joints.clone(), weights.clone()),
        Some(SkinWeightsIR::Eight { joints, weights }) => (joints.iter().map(|j| [j[0], j[1], j[2], j[3]]).collect(), weights.iter().map(|w| [w[0], w[1], w[2], w[3]]).collect()),
        None => (Vec::new(), Vec::new()),
    };
    (names, heads, tails, sj, sw)
}

pub fn hand_input_from<'a>(label: &'a str, ir: &'a AssetIR, b: &'a HandBones) -> HandProportionsInput<'a> {
    HandProportionsInput { label, positions: &ir.geometry.positions, indices: &ir.geometry.indices, skin_joints: &b.3, skin_weights: &b.4, bone_names: &b.0, bone_heads: &b.1, bone_tails: &b.2 }
}

/// Extracts Valkor/Lyra's open anterior lip seam (`face.mouth_upper_lip` vs `face.mouth_lower_lip`)
/// with non-zero outward normal sum so `seam_cone`'s OBB frame rotates strictly with SE(3).
pub fn extract_lip_seam_ir(ir: &AssetIR) -> AssetIR {
    let (mut out, tris, mut remap) = (AssetIR::new(format!("{}_lip_seam", ir.id)), ir.geometry.indices.as_chunks::<3>().0, BTreeMap::new());
    out.materials.push(specula_asset_ir::MaterialSlotIR { name: "skin".into(), ..Default::default() });
    let mut emit_loop = |lp_key: &str, sm_name: &str| {
        let first = out.geometry.indices.len() as u32;
        if let Some(prov) = ir.provenance.as_ref() {
            for e in &prov.entries {
                if let HandleKind::DrivenBy(s) = &e.handle {
                    if s.strip_prefix("loop::").is_some_and(|l| l.eq_ignore_ascii_case(lp_key)) {
                        for &(s0, e0) in &e.triangle_ranges {
                            for &t in &tris[(s0 as usize).min(tris.len())..(e0 as usize).min(tris.len())] {
                                for &vi in &t {
                                    let ni = *remap.entry(vi).or_insert_with(|| { let id = out.geometry.positions.len() as u32; out.geometry.positions.push(ir.geometry.positions[vi as usize]); out.geometry.normals.push(ir.geometry.normals.get(vi as usize).copied().unwrap_or([0.0, 0.0, 1.0])); id });
                                    out.geometry.indices.push(ni);
                                }
                            }
                        }
                    }
                }
            }
        }
        let cnt = out.geometry.indices.len() as u32 - first;
        if cnt > 0 { out.geometry.submeshes.push(SubmeshIR { name: sm_name.into(), material_index: 0, first_index: first, index_count: cnt, zone_bit: None }); }
    };
    emit_loop("face.mouth_upper_lip", "upper_lip");
    emit_loop("face.mouth_lower_lip", "lower_lip");
    out
}

pub fn extract_foot_and_slab_contact(ir: &AssetIR) -> [ContactPartMesh; 2] {
    let (mut fpos, mut fnrm, mut fidx, mut remap) = (Vec::new(), Vec::new(), Vec::new(), BTreeMap::new());
    let foot_b = ir.skeleton.as_ref().expect("skel").find("foot_l").expect("foot_l") as u16;
    let (mut min_y, mut cx, mut cz, mut n) = (f32::INFINITY, 0.0f64, 0.0f64, 0usize);
    for &t in ir.geometry.indices.as_chunks::<3>().0 {
        if !t.iter().any(|&vi| bone_w(ir, vi as usize, foot_b) >= 0.45) { continue; }
        for &vi in &t {
            let ni = *remap.entry(vi).or_insert_with(|| { let p = ir.geometry.positions[vi as usize]; min_y = min_y.min(p[1]); cx += f64::from(p[0]); cz += f64::from(p[2]); n += 1; let id = fpos.len() as u32; fpos.push(p); fnrm.push(ir.geometry.normals.get(vi as usize).copied().unwrap_or([0.0, 1.0, 0.0])); id });
            fidx.push(ni);
        }
    }
    let ((mx, mz), y0) = (if n > 0 { ((cx / n as f64) as f32, (cz / n as f64) as f32) } else { (0.1, 0.05) }, if min_y.is_finite() { min_y } else { 0.0 });
    [ContactPartMesh { name: "foot_l".into(), positions: fpos, normals: fnrm, indices: fidx }, make_box_part("floor_slab", [mx - 0.25, y0 - 0.06, mz - 0.25], [mx + 0.25, y0, mz + 0.25])]
}

pub fn make_box_part(name: &str, [x0, y0, z0]: [f32; 3], [x1, y1, z1]: [f32; 3]) -> ContactPartMesh {
    let faces: [([[f32; 3]; 4], [f32; 3]); 6] = [
        ([[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], [0.0, 0.0, 1.0]),
        ([[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]], [0.0, 0.0, -1.0]),
        ([[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]], [0.0, 1.0, 0.0]),
        ([[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]], [0.0, -1.0, 0.0]),
        ([[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]], [1.0, 0.0, 0.0]),
        ([[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]], [-1.0, 0.0, 0.0]),
    ];
    let (mut pos, mut nrm, mut idx) = (Vec::with_capacity(24), Vec::with_capacity(24), Vec::with_capacity(36));
    for (vs, n) in faces { let b = pos.len() as u32; pos.extend_from_slice(&vs); nrm.extend_from_slice(&[n; 4]); idx.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]); }
    ContactPartMesh { name: name.into(), positions: pos, normals: nrm, indices: idx }
}

pub fn transform_contact_parts(parts: &[ContactPartMesh], rot: &[[f32; 3]; 3], trans: [f32; 3], s: f32, mir: bool) -> Vec<ContactPartMesh> {
    parts.iter().map(|p| {
        let mut idx = p.indices.clone();
        if mir { for t in idx.as_chunks_mut::<3>().0 { t.swap(1, 2); } }
        ContactPartMesh { name: p.name.clone(), positions: p.positions.iter().map(|&v| xform_pt(v, rot, trans, s, mir)).collect(), normals: p.normals.iter().map(|&n| xform_nrm(n, rot, mir)).collect(), indices: idx }
    }).collect()
}

pub fn bone_w(ir: &AssetIR, vi: usize, bone_id: u16) -> f32 {
    match ir.geometry.skin.as_ref() {
        Some(SkinWeightsIR::Four { joints, weights }) if vi < joints.len() => (0..4).filter(|&k| joints[vi][k] == bone_id).map(|k| weights[vi][k]).sum(),
        Some(SkinWeightsIR::Eight { joints, weights }) if vi < joints.len() => (0..8).filter(|&k| joints[vi][k] == bone_id).map(|k| weights[vi][k]).sum(),
        _ => 0.0,
    }
}

pub fn loop_verts(ir: &AssetIR, needle: &str) -> Vec<usize> {
    let (tris, mut seen) = (ir.geometry.indices.as_chunks::<3>().0, vec![false; ir.geometry.positions.len()]);
    if let Some(prov) = ir.provenance.as_ref() {
        for e in &prov.entries {
            if let HandleKind::DrivenBy(s) = &e.handle {
                if s.strip_prefix("loop::").is_some_and(|l| l.eq_ignore_ascii_case(needle)) {
                    for &(s0, e0) in &e.triangle_ranges { for tri in &tris[(s0 as usize).min(tris.len())..(e0 as usize).min(tris.len())] { for &vi in tri { if let Some(slot) = seen.get_mut(vi as usize) { *slot = true; } } } }
                }
            }
        }
    }
    seen.into_iter().enumerate().filter_map(|(i, b)| b.then_some(i)).collect()
}

pub fn submesh_verts(ir: &AssetIR, pred: impl Fn(&str, &str) -> bool) -> Vec<usize> {
    let (tris, mut seen) = (ir.geometry.indices.as_chunks::<3>().0, vec![false; ir.geometry.positions.len()]);
    for sm in &ir.geometry.submeshes {
        let mn = ir.materials.get(sm.material_index).map_or("", |m| m.name.as_str());
        if !pred(&sm.name.to_ascii_lowercase(), &mn.to_ascii_lowercase()) { continue; }
        let (s, e) = (((sm.first_index as usize) / 3).min(tris.len()), (((sm.first_index + sm.index_count) as usize) / 3).min(tris.len()));
        for tri in &tris[s..e] { for &vi in tri { if let Some(slot) = seen.get_mut(vi as usize) { *slot = true; } } }
    }
    seen.into_iter().enumerate().filter_map(|(i, b)| b.then_some(i)).collect()
}

pub fn assert_finite_json(v: &Json, ctx: &str) {
    match v {
        Json::Num(n) => assert!(n.is_finite(), "{ctx} non-finite JSON number: {n}"),
        Json::Str(s) => assert!(!s.contains("NaN") && !s.contains("Infinity"), "{ctx} non-finite JSON string: {s}"),
        Json::Arr(items) => { for item in items { assert_finite_json(item, ctx); } }
        Json::Obj(fields) => { for (_, val) in fields { assert_finite_json(val, ctx); } }
        Json::Null | Json::Bool(_) => {}
    }
}

pub struct ChaosServer { child: Child, pub port: u16, root: PathBuf, stderr: Arc<Mutex<Vec<String>>> }
impl Drop for ChaosServer {
    fn drop(&mut self) {
        if std::thread::panicking() { if let Ok(g) = self.stderr.lock() { eprintln!("--- CHAOS VK STDERR ---\n{}", g.join("\n")); } }
        let _ = self.child.kill(); let _ = self.child.wait(); let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub fn spawn_chaos_server(recipes: &[(&str, &str)]) -> ChaosServer {
    let root = std::env::temp_dir().join(format!("specula_chaos_e2e_{}_{}", std::process::id(), SRV_SEQ.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&root);
    let proj = root.join("project");
    std::fs::create_dir_all(proj.join("assets/recipes")).expect("mkdir recipes");
    std::fs::write(proj.join("assets/style.json"), CHAOS_STYLE).expect("write style");
    for &(name, src) in recipes { std::fs::write(proj.join(format!("assets/recipes/{name}")), src).expect("write recipe"); }
    let at = |n: &str| root.join(n).display().to_string();
    let mut child = Command::new(env!("CARGO_BIN_EXE_specula"))
        .args(["--headless", "--port", "0", "--tools-default", "core", "--response-format", "detailed", "--reviewer", "sk1", "--settings", &at("settings"), "--captures", &at("captures"), "--worlds", &at("worlds"), "--cache", &at("cache"), "--trace", &at("trace"), "--project"])
        .arg(&proj).current_dir(&root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().expect("spawn");
    let (stderr, (tx, rx)) = (Arc::new(Mutex::new(Vec::new())), mpsc::channel::<String>());
    let (sink, err) = (stderr.clone(), child.stderr.take().expect("stderr"));
    let mut srv = ChaosServer { child, port: 0, root, stderr };
    std::thread::spawn(move || { for line in BufReader::new(err).lines().map_while(Result::ok) { if let Ok(mut g) = sink.lock() { g.push(line.clone()); } let _ = tx.send(line); } });
    let deadline = Instant::now() + Duration::from_secs(90);
    srv.port = loop {
        if let Ok(Some(st)) = srv.child.try_wait() { panic!("engine exited early: {st}"); }
        let rem = deadline.saturating_duration_since(Instant::now()); assert!(!rem.is_zero(), "timed out waiting for MCP port");
        if let Ok(line) = rx.recv_timeout(rem.min(Duration::from_millis(200))) {
            if let Some(p) = line.find("MCP at http://127.0.0.1:").and_then(|pos| line[pos + 24..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u16>().ok()) { std::thread::spawn(move || for _ in rx {}); break p; }
        }
    };
    srv
}

pub fn jp(s: &str) -> Json { Json::parse(s).expect("valid static json") }
fn v3(p: [f64; 3]) -> Json { Json::arr(p.map(Json::from)) }

pub fn call_ok(c: &mut Client, tool: &str, args: Json) -> Json {
    let deadline = Instant::now() + Duration::from_secs(240);
    loop {
        let r = c.call(tool, args.clone()).unwrap_or_else(|e| panic!("{tool}: {e:?}"));
        let parsed = Json::parse(&r.text).unwrap_or_else(|e| panic!("{tool} parse: {e}\n{}", r.text));
        if r.is_error && parsed.get("error").and_then(Json::as_str) == Some("still_building") && Instant::now() < deadline { std::thread::sleep(Duration::from_millis(200)); continue; }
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
        let (did, cls) = ((si + 1) as u32, classify_part(&sm.name, ir.materials.get(sm.material_index).map_or("", |m| m.name.as_str())));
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
                    if w0 >= -1e-4 && w1 >= -1e-4 && 1.0 - w0 - w1 >= -1e-4 {
                        let z = w0 * a[2] + w1 * b[2] + (1.0 - w0 - w1) * c[2];
                        let gi = py * wu + px;
                        if z > depth[gi] { depth[gi] = z; dids[gi] = did; }
                    }
                }
            }
        }
    }
    (dids, depth, inv, cls_map)
}

#[allow(clippy::too_many_arguments)]
pub fn run_vulkan_stress_for_character(
    c: &mut Client, label: &str, ent_path: &str, world_x: f64, ir: &AssetIR, rest: &[[f32; 3]],
    expr_pos: &[[f32; 3]], expr_preset: &str, expr_aus: &str, lip_flare_mm: f32, save_sheet_path: Option<&Path>,
) -> Json {
    let lm: BTreeMap<String, [f32; 3]> = ir.sockets.iter().map(|s| (s.name.clone(), resolve_socket_world(ir, s).0)).collect();
    let (eye_l, stom) = (lm.get("head.eye_l.pupil").copied().unwrap_or([0.032, 1.645, 0.082]), lm.get("head.mouth.stomion").copied().unwrap_or([0.0, 1.59, 0.085]));
    let (hy, sh) = (f64::from(eye_l[1]), |p: [f64; 3]| [p[0] + world_x, p[1], p[2]]);
    let ((pw, ph), pe, pt, pf) = ((320u32, 320u32), [0.14, hy + 0.04, 0.65], [0.0, hy, 0.04], 26.0);
    let (pdids, pdep, pinv, cmap) = rasterize_masks(ir, rest, pe, pt, pf, pw, ph);
    call_ok(c, "world_env", jp(STUDIO_KEY_ENV));
    let (kpbr, knrm, korm, kspc) = (capture_form(c, sh(pe), sh(pt), pf, pw, ph, None), capture_form(c, sh(pe), sh(pt), pf, pw, ph, Some("normals")), capture_form(c, sh(pe), sh(pt), pf, pw, ph, Some("orm")), capture_form(c, sh(pe), sh(pt), pf, pw, ph, Some("specular")));
    call_ok(c, "world_env", jp(GRAZING_82_ENV));
    let (gpbr, gnrm, gorm, gspc) = (capture_form(c, sh(pe), sh(pt), pf, pw, ph, None), capture_form(c, sh(pe), sh(pt), pf, pw, ph, Some("normals")), capture_form(c, sh(pe), sh(pt), pf, pw, ph, Some("orm")), capture_form(c, sh(pe), sh(pt), pf, pw, ph, Some("specular")));
    let sc = audit_specular_craft_multi(&[
        SpecularCraftFrame { label: "studio_key", width: pw, height: ph, specular_rgba: &kspc, orm_rgba: &korm, normals_rgba: &knrm, depth: &pdep, draw_ids: &pdids, inv_view_proj: pinv },
        SpecularCraftFrame { label: "grazing_82deg", width: pw, height: ph, specular_rgba: &gspc, orm_rgba: &gorm, normals_rgba: &gnrm, depth: &pdep, draw_ids: &pdids, inv_view_proj: pinv },
    ], &cmap, &SpecularCraftConfig { require_skin: true, require_hair: true, ..Default::default() });

    call_ok(c, "world_env", jp(STUDIO_KEY_ENV));
    let ((ew, eh), ee, et, ef) = ((256u32, 256u32), [f64::from(eye_l[0]) + 0.008, f64::from(eye_l[1]) + 0.002, f64::from(eye_l[2]) + 0.16], [f64::from(eye_l[0]), f64::from(eye_l[1]), f64::from(eye_l[2])], 22.0);
    let (edids, edep, _, ecls) = rasterize_masks(ir, rest, ee, et, ef, ew, eh);
    let eye_ids: Vec<u32> = ecls.iter().filter_map(|(&d, &cl)| cl.is_eye_or_cornea().then_some(d)).collect();
    let (epbr, ealb, espc) = (capture_form(c, sh(ee), sh(et), ef, ew, eh, None), capture_form(c, sh(ee), sh(et), ef, ew, eh, Some("albedo")), capture_form(c, sh(ee), sh(et), ef, ew, eh, Some("specular")));
    let c8 = audit_corneal_catchlight_v8(ew, eh, &epbr, &ealb, Some(&espc), &edids, &edep, &CornealCatchlightConfig::sight_next(eye_ids));

    call_ok(c, "anim_expression", Json::obj([("path", Json::from(ent_path)), ("preset", Json::from(expr_preset)), ("intensity", Json::from(1.0)), ("asymmetry", Json::from(0.0)), ("micro_life", Json::Bool(false)), ("blend_s", Json::from(0.0)), ("au_overrides", jp(expr_aus))]));
    let ((mw, mh), me, mt, mf) = ((320u32, 320u32), [f64::from(stom[0]), f64::from(stom[1]) - 0.014, f64::from(stom[2]) + 0.23], [f64::from(stom[0]), f64::from(stom[1]) - 0.012, f64::from(stom[2]) - 0.04], 22.0);
    let (mdids, mdep, minv, mcls) = rasterize_masks(ir, expr_pos, me, mt, mf, mw, mh);
    let (mpbr, mnrm, morm) = (capture_form(c, sh(me), sh(mt), mf, mw, mh, None), capture_form(c, sh(me), sh(mt), mf, mw, mh, Some("normals")), capture_form(c, sh(me), sh(mt), mf, mw, mh, Some("orm")));
    // Active `au18`/`au22` lip-pucker/funnel trumpets add `>= 3.8 mm` `Viseme::O` forward eversion
    // onto `~5.0 mm` clinical resting lip thickness (`<= 10.5 mm`), whereas wide shouts stay `<= 7.5 mm`.
    let has_trumpet = expr_aus.contains("\"au22\"") || expr_aus.contains("\"au18\"");
    let g3 = audit_oral_depth_and_tongue(mw, mh, &mpbr, &mnrm, &morm, &mdids, &mdep, &minv, &OralDepthTongueConfig {
        teeth_ids: mcls.iter().filter_map(|(&d, &cl)| cl.is_teeth().then_some(d)).collect(),
        tongue_ids: mcls.iter().filter_map(|(&d, &cl)| cl.is_mouth_tongue().then_some(d)).collect(),
        oral_cavity_ids: mcls.iter().filter_map(|(&d, &cl)| cl.is_oral_cavity().then_some(d)).collect(),
        expr_lip_flare_over_teeth_mm: Some(lip_flare_mm),
        max_lip_flare_over_teeth_mm: if has_trumpet { 10.5 } else { 7.5 },
        ..Default::default()
    });
    if let Some(path) = save_sheet_path {
        compose_2x2_sheet(path, label, (&kpbr, pw, ph, "STUDIO KEY"), (&gpbr, pw, ph, "82 DEG GRAZING RIM"), (&epbr, ew, eh, "EYE CATCHLIGHT V8"), (&mpbr, mw, mh, "EXTREME FACS MOUTH"));
    }
    Json::obj([("label", Json::from(label)), ("specular_craft_multi", sc.to_json()), ("corneal_catchlight_v8", c8.to_json()), ("oral_depth_and_tongue", g3.to_json())])
}

fn compose_2x2_sheet(out_path: &Path, title: &str, p0: (&[u8], u32, u32, &str), p1: (&[u8], u32, u32, &str), p2: (&[u8], u32, u32, &str), p3: (&[u8], u32, u32, &str)) {
    let (cw, ch, pad, hdr, cap) = (320u32, 320u32, 8u32, 28u32, 20u32);
    let (ow, oh) = (pad * 3 + cw * 2, hdr + pad * 3 + (ch + cap) * 2);
    let mut canvas = Canvas::new(ow, oh, [16, 18, 24, 255]);
    canvas.fill_rect(0, 0, ow as i32, hdr as i32, [10, 12, 18, 255]);
    canvas.draw_text(10, 10, &format!("SPECULA CHAOS STRESS: {title}"), [242, 246, 252, 255], 1);
    for (idx, &(rgba, iw, ih, lbl)) in [p0, p1, p2, p3].iter().enumerate() {
        let (ox, oy) = (pad + (idx % 2) as u32 * (cw + pad), hdr + pad + (idx / 2) as u32 * (ch + cap + pad));
        canvas.fill_rect(ox as i32, oy as i32, cw as i32, cap as i32, [24, 28, 38, 255]);
        canvas.draw_text(ox as i32 + 6, oy as i32 + 6, lbl, [168, 218, 255, 255], 1);
        let (dy0, dx0) = (oy + cap + (ch.saturating_sub(ih)) / 2, ox + (cw.saturating_sub(iw)) / 2);
        for py in 0..ih.min(ch) {
            let (src, dst, n) = ((py * iw * 4) as usize, (((dy0 + py) * ow + dx0) * 4) as usize, (iw.min(cw) * 4) as usize);
            canvas.rgba[dst..dst + n].copy_from_slice(&rgba[src..src + n]);
        }
    }
    if let Some(parent) = out_path.parent() { std::fs::create_dir_all(parent).expect("mkdir out"); }
    std::fs::write(out_path, canvas.to_png()).expect("write chaos png");
}
