//! Distinct multi-domain hero recipes & styles for the Hot E2E Diverse-Model Verification Suite:
//! - Ancient Spearman (reference baseline: 20yo muscular male, 1.80 m, 35 mm spear grip)
//! - Model A: "Artemis" (26yo athletic female archer, 1.66 m, auburn layered hair, tunic+belt, 24 mm recurve bow)
//! - Model B: "Borin" (52yo broad elder blacksmith, 1.72 m, iron-grey hair+beard, 32 mm bronze war-hammer)
//! - Model C: "Kaelen" (predatory quadruped stalker `body_plan` + upper/lower fangs/teeth/tongue + claws + dark fur mane)
//! - Model D: "Aegis" (ornate bronze & ash war-halberd / wrought-bronze 6-strut shield-lantern + embossed buckler + crescent steel blade)

use std::collections::BTreeMap;

use specula_anim::facial::Au;
use specula_asset_ir::{AssetIR, SkinWeightsIR};
use specula_model::{math3, recipe::{build, BuildParams}, Style};
use specula_sight::geom::resolve_socket_world;
use specula_sight::{ContactPartMesh, EarMorphologyConfig, ForeheadBrowFuryConfig, ReliefFloorConfig};

#[path = "e2e_diverse_recipes/kaelen.rs"]
mod kaelen;

pub use kaelen::kaelen_recipe;

pub struct HumanSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub recipe_file: &'static str,
    pub recipe_src: &'static str,
    pub stature_m: f64,
    pub muscle: f32,
    pub is_female: bool,
    pub grip_radius_m: f32,
    pub grip_label: &'static str,
    pub expr_aus_json: &'static str,
    pub expr_aus: &'static [(Au, f32)],
    pub rel_cfg: ReliefFloorConfig,
    pub g1_cfg: ForeheadBrowFuryConfig,
    pub g4_cfg: EarMorphologyConfig,
}

const SHOUT_LIST: &[(Au, f32)] = &[
    (Au::Au4, 1.0), (Au::Au5, 0.0), (Au::Au7, 0.85), (Au::Au9, 0.55), (Au::Au17, 0.55),
    (Au::Au23, 0.0), (Au::Au24, 0.0), (Au::Au10, 1.0), (Au::Au16, 1.0), (Au::Au20, 0.95),
    (Au::Au25, 1.0), (Au::Au26, 0.75), (Au::Au27, 1.0),
];
const SNARL_LIST: &[(Au, f32)] = &[
    (Au::Au4, 1.0), (Au::Au5, 0.0), (Au::Au7, 0.85), (Au::Au9, 0.70), (Au::Au17, 0.50),
    (Au::Au23, 0.0), (Au::Au24, 0.0), (Au::Au10, 1.0), (Au::Au16, 1.0), (Au::Au20, 0.90),
    (Au::Au25, 1.0), (Au::Au26, 0.75), (Au::Au27, 1.0),
];
const ROAR_LIST: &[(Au, f32)] = &[
    (Au::Au4, 1.0), (Au::Au5, 0.0), (Au::Au7, 0.90), (Au::Au9, 0.60), (Au::Au17, 0.55),
    (Au::Au23, 0.0), (Au::Au24, 0.0), (Au::Au10, 1.0), (Au::Au16, 1.0), (Au::Au20, 0.95),
    (Au::Au25, 1.0), (Au::Au26, 0.80), (Au::Au27, 1.0),
];

pub fn human_specs() -> [HumanSpec; 3] {
    [
        HumanSpec {
            id: "artemis", title: "ARTEMIS (26YO F ARCHER, 1.66M, 24MM RECURVE BOW)", recipe_file: "artemis.json",
            recipe_src: artemis_recipe(), stature_m: 1.66, muscle: 0.55, is_female: true,
            grip_radius_m: 0.012, grip_label: "24MM RECURVE BOW", expr_aus_json: SNARL_AUS, expr_aus: SNARL_LIST,
            rel_cfg: ReliefFloorConfig { muscle: 0.55, ..Default::default() },
            g1_cfg: ForeheadBrowFuryConfig::default(),
            g4_cfg: EarMorphologyConfig::default(),
        },
        HumanSpec {
            id: "borin", title: "BORIN (52YO M SMITH, 1.72M, 32MM WAR-HAMMER)", recipe_file: "borin.json",
            recipe_src: borin_recipe(), stature_m: 1.72, muscle: 0.80, is_female: false,
            grip_radius_m: 0.016, grip_label: "32MM WAR-HAMMER", expr_aus_json: ROAR_AUS, expr_aus: ROAR_LIST,
            rel_cfg: ReliefFloorConfig { muscle: 0.80, ..Default::default() },
            g1_cfg: ForeheadBrowFuryConfig::default(),
            g4_cfg: EarMorphologyConfig::default(),
        },
        HumanSpec {
            id: "spearman", title: "ANCIENT SPEARMAN (20YO M, 1.80M, 35MM SPEAR)", recipe_file: "spearman.json",
            recipe_src: spearman_recipe(), stature_m: 1.80, muscle: 0.95, is_female: false,
            grip_radius_m: 0.0175, grip_label: "35MM SPEAR GRIP", expr_aus_json: SHOUT_AUS, expr_aus: SHOUT_LIST,
            rel_cfg: ReliefFloorConfig { muscle: 0.95, ..Default::default() },
            g1_cfg: ForeheadBrowFuryConfig::default(),
            g4_cfg: EarMorphologyConfig::default(),
        },
    ]
}

/// Builds the character's gripped prop (`bow_riser`, `hammer_haft`, or `spear_pole`), aligns its
/// `grip.handle` socket to `grip_tgt`, and pairs its handle surface with posed `hand_r_skin`.
pub fn build_gripped_prop_contact_pair(
    human_id: &str, ir: &AssetIR, posed_pos: &[[f32; 3]], style: &Style, grip_tgt: [f32; 3], radius_m: f32,
) -> [ContactPartMesh; 2] {
    let prop_src = match human_id {
        "artemis" => artemis_bow_recipe(),
        "borin" => borin_hammer_recipe(),
        _ => grip_pole_recipe("spear_pole", f64::from(radius_m), 1.04, "ash_wood"),
    };
    let prop_m = build(&prop_src, &BuildParams { geometry_only: true, ..BuildParams::new(style) }).expect("build gripped prop");
    let prop_ir = AssetIR::from_specula_model(&prop_m, None).expect("prop AssetIR");
    let handle_p = prop_ir.sockets.iter().find(|s| s.name == "grip.handle").map_or([0.0, 1.0, 0.0], |s| resolve_socket_world(&prop_ir, s).0);
    let shift = math3::sub(grip_tgt, handle_p);
    let (mut p_pos, mut p_nrm, mut p_idx, mut p_map) = (Vec::new(), Vec::new(), Vec::new(), BTreeMap::new());
    for &t in prop_ir.geometry.indices.as_chunks::<3>().0 {
        let pts = t.map(|vi| math3::add(prop_ir.geometry.positions[vi as usize], shift));
        if pts.iter().all(|p| (p[1] - grip_tgt[1]).abs() > 0.16) { continue; }
        for (k, &vi) in t.iter().enumerate() {
            let ni = *p_map.entry(vi).or_insert_with(|| {
                let id = p_pos.len() as u32;
                p_pos.push(pts[k]);
                p_nrm.push(prop_ir.geometry.normals.get(vi as usize).copied().unwrap_or([0.0, 0.0, 1.0]));
                id
            });
            p_idx.push(ni);
        }
    }
    let sk = ir.skeleton.as_ref().expect("human skel");
    let hand_jids: Vec<u16> = ["hand_r", "thumb_1_r", "thumb_2_r", "thumb_3_r", "index_1_r", "index_2_r", "index_3_r", "middle_1_r", "middle_2_r", "middle_3_r", "ring_1_r", "ring_2_r", "ring_3_r", "pinky_1_r", "pinky_2_r", "pinky_3_r"]
        .iter().filter_map(|n| sk.find(n).map(|i| i as u16)).collect();
    let is_hr = |vi: usize| match ir.geometry.skin.as_ref() {
        Some(SkinWeightsIR::Four { joints, weights }) if vi < joints.len() => (0..4).filter(|&k| hand_jids.contains(&joints[vi][k])).map(|k| weights[vi][k]).sum::<f32>() >= 0.45,
        Some(SkinWeightsIR::Eight { joints, weights }) if vi < joints.len() => (0..8).filter(|&k| hand_jids.contains(&joints[vi][k])).map(|k| weights[vi][k]).sum::<f32>() >= 0.45,
        _ => false,
    };
    let (mut h_pos, mut h_nrm, mut h_idx, mut h_map) = (Vec::new(), Vec::new(), Vec::new(), BTreeMap::new());
    for &t in ir.geometry.indices.as_chunks::<3>().0 {
        if !t.iter().all(|&vi| is_hr(vi as usize)) { continue; }
        let fnrm = math3::tri_normal(posed_pos[t[0] as usize], posed_pos[t[1] as usize], posed_pos[t[2] as usize]);
        for &vi in &t {
            let ni = *h_map.entry(vi).or_insert_with(|| { let id = h_pos.len() as u32; h_pos.push(posed_pos[vi as usize]); h_nrm.push([0.0f32; 3]); id });
            h_nrm[ni as usize] = math3::add(h_nrm[ni as usize], fnrm);
            h_idx.push(ni);
        }
    }
    for n in &mut h_nrm { *n = math3::normalize(*n); }
    [
        ContactPartMesh { name: "hand_r_skin".into(), positions: h_pos, normals: h_nrm, indices: h_idx },
        ContactPartMesh { name: "gripped_prop".into(), positions: p_pos, normals: p_nrm, indices: p_idx },
    ]
}

pub const DIVERSE_STYLE: &str = r##"{
  "style": "e2e_diverse_models",
  "palette": {
    "ash_dark": "#472f1c",
    "ash_light": "#704d30",
    "bronze_patina": "#78572b",
    "bronze_bright": "#c99a52"
  },
  "materials": {
    "skin_warrior": {
      "color": "#b3907c", "roughness": 0.68, "specular": 0.26,
      "micro_detail": { "preset": "skin", "size": 64, "seed": 29 },
      "skin": { "preset": "fitzpatrick_3", "scatter_strength": 0.45, "dual_spec_lobe": 0.22 }
    },
    "hair_dark": {
      "color": "#211610", "roughness": 0.38, "specular": 0.14,
      "hair": { "sheen": 0.52, "anisotropy": 0.74, "eumelanin": 0.55, "pheomelanin": 0.08 }
    },
    "beard_dark": {
      "color": "#231711", "roughness": 0.76, "specular": 0.12,
      "hair": { "sheen": 0.14, "anisotropy": 0.70, "eumelanin": 0.50, "pheomelanin": 0.10 }
    },
    "linen_loincloth": { "color": "#b6a284", "roughness": 0.92, "specular": 0.06 },
    "skin_artemis": {
      "color": "#d1ae94", "roughness": 0.64, "specular": 0.25,
      "micro_detail": { "preset": "skin", "size": 64, "seed": 31 },
      "skin": { "preset": "fitzpatrick_2", "scatter_strength": 0.48, "dual_spec_lobe": 0.22 }
    },
    "hair_auburn": {
      "color": "#6e2914", "roughness": 0.36, "specular": 0.16,
      "hair": { "sheen": 0.58, "anisotropy": 0.78, "eumelanin": 0.90, "pheomelanin": 1.75 }
    },
    "huntress_wrap": { "color": "#284634", "roughness": 0.88, "specular": 0.07 },
    "skin_borin": {
      "color": "#8b624a", "roughness": 0.66, "specular": 0.24,
      "micro_detail": { "preset": "skin", "size": 64, "seed": 37 },
      "skin": { "preset": "fitzpatrick_4", "scatter_strength": 0.42, "dual_spec_lobe": 0.22 }
    },
    "hair_silver": {
      "color": "#787c84", "roughness": 0.44, "specular": 0.14,
      "hair": { "sheen": 0.42, "anisotropy": 0.74, "eumelanin": 0.46, "pheomelanin": 0.05 }
    },
    "beard_silver": {
      "color": "#6d7179", "roughness": 0.78, "specular": 0.10,
      "hair": { "sheen": 0.12, "anisotropy": 0.68, "eumelanin": 0.52, "pheomelanin": 0.05 }
    },
    "smith_wrap": { "color": "#3b2a22", "roughness": 0.86, "specular": 0.08 },
    "stalker_hide": {
      "color": "#584f4a", "roughness": 0.70, "specular": 0.20,
      "micro_detail": { "preset": "fur", "size": 64, "seed": 59 }
    },
    "stalker_mane_hair": {
      "color": "#342923", "roughness": 0.46, "specular": 0.15,
      "hair": { "sheen": 0.44, "anisotropy": 0.72, "eumelanin": 2.40, "pheomelanin": 0.12, "medulla_scatter": 0.24 }
    },
    "stalker_fangs": { "color": "#ede6d6", "roughness": 0.22, "specular": 0.64 },
    "stalker_tongue": { "color": "#7a2c32", "roughness": 0.36, "specular": 0.42 },
    "stalker_claws": { "color": "#19171c", "roughness": 0.34, "specular": 0.48 },
    "bronze_base": { "color": "#8a6330", "roughness": 0.34, "metallic": 0.84, "specular": 0.76 },
    "bronze_guard": { "color": "#b48440", "roughness": 0.32, "metallic": 0.86, "specular": 0.78 },
    "bronze_ornate": { "color": "#be8f48", "roughness": 0.30, "metallic": 0.86, "specular": 0.80 },
    "bronze_trim": { "color": "#cfa054", "roughness": 0.26, "metallic": 0.88, "specular": 0.82 },
    "forged_steel": { "color": "#a8aeb6", "roughness": 0.28, "metallic": 0.90, "specular": 0.84 },
    "ash_wood": { "color": "#5e4028", "roughness": 0.66, "specular": 0.20 },
    "leather_grip": { "color": "#45261d", "roughness": 0.74, "specular": 0.16 },
    "bowstring_sinew": { "color": "#cfc2a8", "roughness": 0.72, "specular": 0.12 },
    "lantern_amber": { "color": "#f2a83b", "roughness": 0.18, "metallic": 0.08, "emissive": 0.65, "specular": 0.88 },
    "lantern_flame": { "color": "#ffe082", "roughness": 0.14, "emissive": 0.95, "specular": 0.90 }
  }
}"##;

pub const STUDIO_KEY_ENV: &str = r##"{"sun_direction":[-0.64,0.56,0.52],"sun_color":"#fff0da","sun_intensity":1.82,"ambient_color":"#9ab0cc","ambient_intensity":0.28,"background":"#242933","exposure":0.95,"tonemap":true,"fxaa":true,"shadow":{"enabled":true}}"##;
pub const GRAZING_RIM_ENV: &str = r##"{"sun_direction":[0.92,0.22,-0.32],"sun_color":"#fff2dc","sun_intensity":2.35,"ambient_color":"#8ea4c0","ambient_intensity":0.22,"background":"#242933","exposure":0.95,"tonemap":true,"fxaa":true,"shadow":{"enabled":true}}"##;
pub const SHOUT_AUS: &str = r#"{"au4":1.0,"au5":0.0,"au7":0.85,"au9":0.55,"au17":0.55,"au23":0.0,"au24":0.0,"au10":1.0,"au16":1.0,"au20":0.95,"au25":1.0,"au26":0.75,"au27":1.0}"#;
pub const SNARL_AUS: &str = r#"{"au4":1.0,"au5":0.0,"au7":0.85,"au9":0.70,"au17":0.50,"au23":0.0,"au24":0.0,"au10":1.0,"au16":1.0,"au20":0.90,"au25":1.0,"au26":0.75,"au27":1.0}"#;
pub const ROAR_AUS: &str = r#"{"au4":1.0,"au5":0.0,"au7":0.90,"au9":0.60,"au17":0.55,"au23":0.0,"au24":0.0,"au10":1.0,"au16":1.0,"au20":0.95,"au25":1.0,"au26":0.80,"au27":1.0}"#;
pub const JAW_SNARL_AUS: &str = r#"{"au25":1.0,"au26":0.95,"au27":0.85}"#;

pub fn spearman_recipe() -> &'static str {
    r##"{
      "recipe": 1, "name": "ancient_spearman_ref", "lods": [],
      "rig": { "homo": {
        "sex": "male", "stature": 1.80, "build": -0.10, "age": 20,
        "traits": { "shoulders": 0.90, "chest": 1.15, "waist": -1.35, "hips": -0.75, "biceps": 1.15, "neck": 0.85, "thighs": 0.95, "calves": 0.95 },
        "overrides": { "torso_waist": 0.91, "torso_hips": 0.92, "eye.spacing": 0.064, "eye.opening": 0.0288, "eye.height": 0.0104, "eye.tilt": 3.5, "nose.length": 0.054, "nose.projection": 0.0160, "nose.breadth": 0.035, "nose.root": 0.014, "mouth.breadth": 0.052, "mouth.red_upper": 0.0095, "mouth.red_lower": 0.0120, "mouth.upper_protrusion": 0.0067, "mouth.lower_protrusion": 0.0030, "mouth.sulcus_depth": 0.0052, "jaw.breadth": 0.114, "brow.ridge": 0.009, "brow.length": 0.0442, "cheek.prominence": 0.013, "ear.length": 0.0642, "ear.tilt": 15.0, "ear.protrusion": 0.018, "iris_ratio": 0.475 },
        "expressions_full": true, "hands": true
      }},
      "parts": [
        { "name": "body", "material": "skin_warrior", "shape": {
          "op": "homo_body", "sex": "male", "stature": 1.80, "build": -0.10, "age": 20,
          "traits": { "shoulders": 0.90, "chest": 1.15, "waist": -1.35, "hips": -0.75, "biceps": 1.15, "neck": 0.85, "thighs": 0.95, "calves": 0.95 },
          "overrides": { "torso_waist": 0.91, "torso_hips": 0.92, "eye.spacing": 0.064, "eye.opening": 0.0288, "eye.height": 0.0104, "eye.tilt": 3.5, "nose.length": 0.054, "nose.projection": 0.0160, "nose.breadth": 0.035, "nose.root": 0.014, "mouth.breadth": 0.052, "mouth.red_upper": 0.0095, "mouth.red_lower": 0.0120, "mouth.upper_protrusion": 0.0067, "mouth.lower_protrusion": 0.0030, "mouth.sulcus_depth": 0.0052, "jaw.breadth": 0.114, "brow.ridge": 0.009, "brow.length": 0.0442, "cheek.prominence": 0.013, "ear.length": 0.0642, "ear.tilt": 15.0, "ear.protrusion": 0.018, "iris_ratio": 0.475 },
          "subdiv": 1, "head_detail": true, "muscle": 0.95, "stubble": 0.72, "expressions_full": true, "hands": true,
          "colors": { "skin": "#b3907c", "lip": "#916658", "iris": "#3c2616" }, "surface_tier": "atlas", "atlas_size": 512
        }},
        { "name": "hair", "material": "hair_dark", "shape": { "op": "pilus", "host": "body", "style": "short_crop", "cards": true, "length": 0.055, "curl": "II", "density": 1.35, "volume": 1.05, "eumelanin": 2.45, "pheomelanin": 0.12, "lod": 0, "seed": 41 }},
        { "name": "beard", "material": "beard_dark", "shape": { "op": "pilus", "host": "body", "style": "full_beard", "cards": true, "length": 0.044, "curl": "III", "density": 1.35, "volume": 1.02, "eumelanin": 2.35, "pheomelanin": 0.13, "lod": 0, "seed": 43 }},
        { "name": "brows", "material": "hair_dark", "shape": { "op": "pilus", "host": "body", "style": "brows", "cards": true, "density": 1.35, "volume": 1.25, "eumelanin": 2.45, "lod": 0, "seed": 47 }},
        { "name": "lashes", "material": "hair_dark", "shape": { "op": "pilus", "host": "body", "style": "lashes", "eumelanin": 3.4, "lod": 0, "seed": 53 }},
        { "name": "loincloth", "material": "linen_loincloth", "shape": { "op": "garment", "preset": "loincloth", "host": "body", "hem": 0.46, "ease_m": 0.005, "fabric": "linen", "trim_color": "#54361d", "chains": true }}
      ]
    }"##
}

pub fn artemis_recipe() -> &'static str {
    r##"{
      "recipe": 1, "name": "artemis_huntress", "lods": [],
      "rig": { "homo": {
        "sex": "female", "stature": 1.66, "build": -0.25, "age": 26,
        "traits": { "shoulders": -0.55, "chest": 0.45, "waist": -1.35, "hips": 1.15, "biceps": -0.20, "neck": -0.45, "thighs": 0.75, "calves": 0.35 },
        "overrides": { "torso_waist": 0.86, "torso_hips": 1.12, "limb_slender": 0.94, "eye.spacing": 0.060, "eye.opening": 0.0290, "eye.height": 0.0114, "eye.tilt": 6.0, "nose.length": 0.046, "nose.projection": 0.0142, "nose.breadth": 0.0295, "nose.root": 0.012, "mouth.breadth": 0.048, "mouth.red_upper": 0.0102, "mouth.red_lower": 0.0126, "jaw.breadth": 0.092, "brow.ridge": 0.0072, "brow.length": 0.0410, "cheek.prominence": 0.0165, "ear.length": 0.0595, "ear.tilt": 14.0, "ear.protrusion": 0.0185, "iris_ratio": 0.495 },
        "expressions_full": true, "hands": true
      }},
      "parts": [
        { "name": "body", "material": "skin_artemis", "shape": {
          "op": "homo_body", "sex": "female", "stature": 1.66, "build": -0.25, "age": 26,
          "traits": { "shoulders": -0.55, "chest": 0.45, "waist": -1.35, "hips": 1.15, "biceps": -0.20, "neck": -0.45, "thighs": 0.75, "calves": 0.35 },
          "overrides": { "torso_waist": 0.86, "torso_hips": 1.12, "limb_slender": 0.94, "eye.spacing": 0.060, "eye.opening": 0.0290, "eye.height": 0.0114, "eye.tilt": 6.0, "nose.length": 0.046, "nose.projection": 0.0142, "nose.breadth": 0.0295, "nose.root": 0.012, "mouth.breadth": 0.048, "mouth.red_upper": 0.0102, "mouth.red_lower": 0.0126, "jaw.breadth": 0.092, "brow.ridge": 0.0072, "brow.length": 0.0410, "cheek.prominence": 0.0165, "ear.length": 0.0595, "ear.tilt": 14.0, "ear.protrusion": 0.0185, "iris_ratio": 0.495 },
          "subdiv": 1, "head_detail": true, "muscle": 0.55, "stubble": 0.0, "expressions_full": true, "hands": true,
          "colors": { "skin": "#d1ae94", "lip": "#b06562", "iris": "#3c754d" }, "surface_tier": "atlas", "atlas_size": 512
        }},
        { "name": "hair", "material": "hair_auburn", "shape": { "op": "pilus", "host": "body", "style": "short_crop", "cards": true, "length": 0.072, "curl": "III", "density": 1.48, "volume": 1.15, "eumelanin": 0.90, "pheomelanin": 1.75, "lod": 0, "seed": 103 }},
        { "name": "brows", "material": "hair_auburn", "shape": { "op": "pilus", "host": "body", "style": "brows", "cards": true, "density": 1.18, "volume": 0.90, "eumelanin": 1.75, "pheomelanin": 0.50, "lod": 0, "seed": 107 }},
        { "name": "lashes", "material": "hair_dark", "shape": { "op": "pilus", "host": "body", "style": "lashes", "eumelanin": 3.4, "lod": 0, "seed": 113 }},
        { "name": "huntress_tunic", "material": "huntress_wrap", "shape": { "op": "garment", "preset": "tunic", "host": "body", "hem": 0.44, "sleeve_len": 0.0, "collar": "v_neck", "ease_m": 0.009, "fabric": "linen", "trim_color": "#b88a46", "chains": true }},
        { "name": "huntress_belt", "material": "leather_grip", "shape": { "op": "garment", "preset": "belt", "host": "body", "ease_m": 0.012, "chains": true }}
      ]
    }"##
}

pub fn borin_recipe() -> &'static str {
    r##"{
      "recipe": 1, "name": "borin_blacksmith", "lods": [],
      "rig": { "homo": {
        "sex": "male", "stature": 1.72, "build": 0.65, "age": 52,
        "traits": { "shoulders": 1.25, "chest": 1.35, "waist": 0.40, "hips": 0.25, "biceps": 1.25, "neck": 1.15, "thighs": 1.05, "calves": 1.00 },
        "overrides": { "eye.spacing": 0.066, "eye.opening": 0.0285, "eye.height": 0.0102, "eye.tilt": 2.0, "nose.length": 0.055, "nose.projection": 0.0175, "nose.breadth": 0.039, "mouth.breadth": 0.055, "mouth.red_upper": 0.0092, "mouth.red_lower": 0.0115, "jaw.breadth": 0.122, "brow.ridge": 0.0105, "brow.length": 0.0455, "cheek.prominence": 0.014, "ear.length": 0.0655, "ear.tilt": 14.5, "ear.protrusion": 0.019, "iris_ratio": 0.470 },
        "expressions_full": true, "hands": true
      }},
      "parts": [
        { "name": "body", "material": "skin_borin", "shape": {
          "op": "homo_body", "sex": "male", "stature": 1.72, "build": 0.65, "age": 52,
          "traits": { "shoulders": 1.25, "chest": 1.35, "waist": 0.40, "hips": 0.25, "biceps": 1.25, "neck": 1.15, "thighs": 1.05, "calves": 1.00 },
          "overrides": { "eye.spacing": 0.066, "eye.opening": 0.0285, "eye.height": 0.0102, "eye.tilt": 2.0, "nose.length": 0.055, "nose.projection": 0.0175, "nose.breadth": 0.039, "mouth.breadth": 0.055, "mouth.red_upper": 0.0092, "mouth.red_lower": 0.0115, "jaw.breadth": 0.122, "brow.ridge": 0.0105, "brow.length": 0.0455, "cheek.prominence": 0.014, "ear.length": 0.0655, "ear.tilt": 14.5, "ear.protrusion": 0.019, "iris_ratio": 0.470 },
          "subdiv": 1, "head_detail": true, "muscle": 0.80, "stubble": 0.42, "expressions_full": true, "hands": true,
          "colors": { "skin": "#8b624a", "lip": "#764c3f", "iris": "#4d6474" }, "surface_tier": "atlas", "atlas_size": 512
        }},
        { "name": "hair", "material": "hair_silver", "shape": { "op": "pilus", "host": "body", "style": "short_crop", "cards": true, "length": 0.050, "curl": "II", "density": 1.32, "volume": 1.00, "eumelanin": 0.46, "pheomelanin": 0.05, "dye": "#787c84", "lod": 0, "seed": 289 }},
        { "name": "beard", "material": "beard_silver", "shape": { "op": "pilus", "host": "body", "style": "full_beard", "cards": true, "length": 0.062, "curl": "III", "density": 1.40, "volume": 1.08, "eumelanin": 0.52, "pheomelanin": 0.05, "dye": "#6d7179", "lod": 0, "seed": 203 }},
        { "name": "brows", "material": "hair_silver", "shape": { "op": "pilus", "host": "body", "style": "brows", "cards": true, "density": 1.35, "volume": 1.22, "eumelanin": 0.62, "dye": "#656970", "lod": 0, "seed": 207 }},
        { "name": "lashes", "material": "hair_dark", "shape": { "op": "pilus", "host": "body", "style": "lashes", "eumelanin": 2.8, "lod": 0, "seed": 211 }},
        { "name": "smith_wrap", "material": "smith_wrap", "shape": { "op": "garment", "preset": "loincloth", "host": "body", "hem": 0.48, "ease_m": 0.006, "fabric": "linen", "trim_color": "#b38444", "chains": true }}
      ]
    }"##
}

/// Artemis's curved laminated ashwood recurve hunter's bow (24 mm leather grip riser at `grip.handle`).
pub fn artemis_bow_recipe() -> String {
    r##"{
      "recipe": 1, "name": "bow_riser", "lods": [], "smooth_angle": 36,
      "sockets": { "grip.handle": { "at": [0.0, 0.94, 0.0], "forward": [0.86, 0.0, 0.51], "up": [0.0, 1.0, 0.0], "radius": 0.012 } },
      "parts": [
        { "name": "bow_limb_lo", "material": "ash_wood", "shape": {
          "op": "sweep", "profile": { "sides": 14, "radius": 0.0114 },
          "path": [[0.0, 0.24, -0.148], [0.0, 0.34, -0.172], [0.0, 0.52, -0.132], [0.0, 0.66, -0.044], [0.0, 0.77, 0.0]],
          "scales": [0.54, 0.68, 0.86, 0.95, 0.98], "caps": true, "smooth": 2
        }},
        { "name": "bow_limb_hi", "material": "ash_wood", "shape": {
          "op": "sweep", "profile": { "sides": 14, "radius": 0.0114 },
          "path": [[0.0, 1.11, 0.0], [0.0, 1.22, -0.044], [0.0, 1.36, -0.132], [0.0, 1.54, -0.172], [0.0, 1.64, -0.148]],
          "scales": [0.98, 0.95, 0.86, 0.68, 0.54], "caps": true, "smooth": 2
        }},
        { "name": "leather_riser", "material": "leather_grip", "shape": {
          "op": "lathe", "segments": 22, "caps": true,
          "profile": [[0.0112, 0.30], [0.0116, 0.79], [0.0122, 0.82], [0.0122, 0.925], [0.0122, 1.06], [0.0116, 1.09], [0.0112, 1.55]]
        }},
        { "name": "riser_ferrule_lo", "material": "bronze_trim", "shape": { "op": "cylinder", "radius": 0.0135, "radius_top": 0.0128, "height": 0.022, "sides": 18, "bevel": 0.002 }, "ops": [{ "op": "move", "by": [0.0, 0.752, 0.0] }] },
        { "name": "riser_ferrule_hi", "material": "bronze_trim", "shape": { "op": "cylinder", "radius": 0.0128, "radius_top": 0.0135, "height": 0.022, "sides": 18, "bevel": 0.002 }, "ops": [{ "op": "move", "by": [0.0, 1.106, 0.0] }] },
        { "name": "nock_lo", "material": "bronze_ornate", "shape": { "op": "cone", "radius": 0.009, "height": 0.036, "sides": 14 }, "ops": [{ "op": "rotate", "deg": [155, 0, 0] }, { "op": "move", "by": [0.0, 0.245, -0.148] }] },
        { "name": "nock_hi", "material": "bronze_ornate", "shape": { "op": "cone", "radius": 0.009, "height": 0.036, "sides": 14 }, "ops": [{ "op": "rotate", "deg": [25, 0, 0] }, { "op": "move", "by": [0.0, 1.635, -0.148] }] },
        { "name": "bowstring", "material": "bowstring_sinew", "shape": { "op": "cylinder", "radius": 0.0022, "height": 1.39, "sides": 8 }, "ops": [{ "op": "move", "by": [0.0, 0.245, -0.148] }] }
      ]
    }"##.to_owned()
}

/// Borin's bronze-headed smith's war-hammer (32 mm leather-wrapped ash handle at `grip.handle`).
pub fn borin_hammer_recipe() -> String {
    r##"{
      "recipe": 1, "name": "hammer_haft", "lods": [], "smooth_angle": 30,
      "sockets": { "grip.handle": { "at": [0.0, 0.98, 0.0], "forward": [0.86, 0.0, 0.51], "up": [0.0, 1.0, 0.0], "radius": 0.016 } },
      "parts": [
        { "name": "pommel_cap", "material": "bronze_base", "shape": { "op": "lathe", "segments": 20, "caps": true, "profile": [[0.0, 0.0], [0.022, 0.02], [0.024, 0.05], [0.017, 0.11]] }},
        { "name": "ash_haft", "material": "ash_wood", "shape": { "op": "loft", "outline": { "sides": 18, "radius": 1.0 }, "stations": [[0.0155, 0.10], [0.0156, 0.84], [0.0165, 1.14], [0.0195, 1.44]] }},
        { "name": "leather_grip", "material": "leather_grip", "shape": { "op": "lathe", "segments": 22, "caps": true, "profile": [[0.0156, 0.83], [0.0162, 0.86], [0.0160, 0.98], [0.0162, 1.10], [0.0156, 1.13]] }},
        { "name": "head_socket", "material": "bronze_guard", "shape": { "op": "lathe", "segments": 20, "caps": true, "profile": [[0.022, 1.32], [0.026, 1.38], [0.032, 1.44], [0.032, 1.56], [0.020, 1.60], [0.0, 1.66]] }},
        { "name": "hammer_block", "material": "bronze_ornate", "shape": { "op": "box", "size": [0.072, 0.092, 0.145], "bevel": 0.010 }, "ops": [{ "op": "move", "by": [0.0, 1.455, 0.0] }] },
        { "name": "hammer_face", "material": "forged_steel", "shape": { "op": "cylinder", "radius": 0.044, "radius_top": 0.048, "height": 0.045, "sides": 8, "bevel": 0.005 }, "ops": [{ "op": "rotate", "deg": [90, 0, 0] }, { "op": "move", "by": [0.0, 1.501, 0.068] }] },
        { "name": "hammer_peen", "material": "bronze_trim", "shape": { "op": "loft", "outline": [[0.0, 0.034], [0.026, 0.0], [0.0, -0.034], [-0.026, 0.0]], "stations": [[1.0, 0.0], [0.72, 0.045], [0.35, 0.095], [0.08, 0.125]] }, "ops": [{ "op": "rotate", "deg": [-90, 0, 0] }, { "op": "move", "by": [0.0, 1.501, -0.065] }] }
      ]
    }"##.to_owned()
}

pub fn grip_pole_recipe(name: &str, radius_m: f64, grip_y: f64, mat: &str) -> String {
    let (y0, y1, y2, y3) = (
        (grip_y - 0.15).max(0.06), (grip_y - 0.12).max(0.09),
        (grip_y + 0.12).min(1.62), (grip_y + 0.15).min(1.65),
    );
    format!(
        r##"{{
          "recipe": 1, "name": "{name}", "lods": [], "smooth_angle": 30,
          "sockets": {{ "grip.handle": {{ "at": [0.0, {grip_y:.3}, 0.0], "forward": [0.86, 0.0, 0.51], "up": [0.0, 1.0, 0.0], "radius": {radius_m:.4} }} }},
          "parts": [
            {{ "name": "shaft", "material": "{mat}", "shape": {{ "op": "lathe", "segments": 22, "caps": true, "profile": [[{radius_m:.4}, 0.0], [{radius_m:.4}, {y0:.3}], [{radius_m:.4}, {y1:.3}], [{radius_m:.4}, {grip_y:.3}], [{radius_m:.4}, {y2:.3}], [{radius_m:.4}, {y3:.3}], [{radius_m:.4}, 1.68]] }} }},
            {{ "name": "cap_top", "material": "bronze_ornate", "shape": {{ "op": "cone", "radius": {cap_r:.4}, "height": 0.18, "sides": 16 }}, "ops": [{{ "op": "move", "by": [0.0, 1.68, 0.0] }}] }}
          ]
        }}"##,
        cap_r = radius_m * 1.45,
    )
}

/// Ornate bronze & ash war-halberd / shield-lantern hero prop with hammered-bronze patina texture,
/// turned fluted ash shaft, bronze ferrules, leather `grip.handle`, 6-strut arched wrought-bronze
/// lantern cage around glowing amber glass & flame core, front-left curved embossed parrying buckler
/// (umbo boss, concentric rim moulding, 8 perimeter rivets), swept crescent steel halberd blade & diamond spear tip.
pub fn aegis_recipe(guard_y_default: f64, guard_w_default: f64, haft_r_default: f64) -> String {
    format!(
        r##"{{
          "recipe": 1, "name": "aegis_shield_halberd", "lods": [], "smooth_angle": 28,
          "textures": {{
            "bronze_patina_tex": {{
              "texgraph": 1, "name": "bronze_patina_tex", "size": 128, "seed": 53,
              "nodes": {{
                "hammer": {{ "op": "noise", "kind": "fbm", "scale": 16, "octaves": 3, "seed": 53 }},
                "albedo": {{ "op": "blend", "a": {{ "color": "bronze_patina" }}, "b": {{ "color": "bronze_bright" }}, "mode": "mix", "mask": "hammer" }},
                "rough": {{ "op": "levels", "in": "hammer", "out_range": [0.40, 0.24] }}
              }},
              "outputs": {{ "base_color": "albedo", "height": "hammer", "normal_strength": 1.2, "roughness": "rough", "metallic": 0.86 }}
            }}
          }},
          "params": {{
            "guard_y": {{ "default": {guard_y_default:.4}, "min": 0.76, "max": 1.18 }},
            "guard_w": {{ "default": {guard_w_default:.4}, "min": 0.24, "max": 0.56 }},
            "haft_r":  {{ "default": {haft_r_default:.4},  "min": 0.022, "max": 0.055 }}
          }},
          "sockets": {{ "grip.handle": {{ "at": [0.0, 0.82, 0.0], "forward": [0.0, 0.0, 1.0], "up": [0.0, 1.0, 0.0], "radius": 0.043 }} }},
          "parts": [
            {{ "name": "base_ferrule", "material": "bronze_base",
               "shape": {{ "op": "lathe", "segments": 28, "caps": true,
                 "profile": [[0.118, 0.0], [0.122, 0.018], [0.104, 0.036], [0.092, 0.062], [0.068, 0.095], [0.058, 0.125], [0.048, 0.142]] }} }},
            {{ "name": "butt_spike_collar", "material": "bronze_trim",
               "shape": {{ "op": "torus", "radius": 0.062, "tube": 0.010, "segments": 24, "sides": 12 }},
               "ops": [{{ "op": "move", "by": [0.0, 0.096, 0.0] }}] }},
            {{ "name": "ash_haft", "material": "ash_wood",
               "shape": {{ "op": "loft", "outline": {{ "star": 12, "radius": 1.0, "inner": 0.96 }},
                 "stations": [["haft_r", 0.14], ["haft_r * 1.04", 0.38], ["haft_r * 1.08", 0.56], [0.0445, 0.67], [0.045, 0.6995]] }},
               "ops": [{{ "op": "noise_tint", "amount": 0.16, "scale": 0.08 }}, {{ "op": "ao", "amount": 0.25 }}] }},
            {{ "name": "mid_ferrule", "material": "bronze_trim",
               "shape": {{ "op": "lathe", "segments": 24, "caps": true,
                 "profile": [[0.041, 0.37], [0.047, 0.39], [0.049, 0.41], [0.047, 0.43], [0.041, 0.45]] }} }},
            {{ "name": "leather_wrap", "material": "leather_grip",
               "shape": {{ "op": "lathe", "segments": 24, "caps": true,
                 "profile": [[0.045, 0.70], [0.043, 0.74], [0.0445, 0.78], [0.043, 0.82], [0.0445, 0.86], [0.043, 0.90], [0.043, 0.94]] }} }},
            {{ "name": "bronze_guard", "material": "bronze_guard",
               "shape": {{ "op": "box", "size": ["guard_w", 0.072, 0.142], "bevel": 0.014 }},
               "ops": [{{ "op": "noise_tint", "amount": 0.12, "scale": 0.06 }}, {{ "op": "ao", "amount": 0.22 }}, {{ "op": "move", "by": [0.0, "guard_y", 0.0] }}] }},
            {{ "name": "guard_quillon_tips", "material": "bronze_trim",
               "shape": {{ "op": "lathe", "segments": 18, "caps": true,
                 "profile": [[0.0, 0.0], [0.022, 0.012], [0.032, 0.036], [0.024, 0.062], [0.0, 0.078]] }},
               "ops": [{{ "op": "rotate", "deg": [0, 0, -90] }}, {{ "op": "move", "by": ["guard_w * 0.5 - 0.025", "guard_y + 0.036", 0.0] }}, {{ "op": "mirror", "axis": "x", "keep": true }}] }},
            {{ "name": "lantern_seat_collar", "material": "bronze_trim",
               "shape": {{ "op": "lathe", "segments": 24, "caps": true,
                 "profile": [[0.096, 0.0], [0.104, 0.018], [0.092, 0.042], [0.074, 0.056]] }},
               "ops": [{{ "op": "move", "by": [0.0, "guard_y + 0.070", 0.0] }}] }},
            {{ "name": "lantern_glass", "material": "lantern_amber",
               "shape": {{ "op": "lathe", "segments": 20, "caps": true,
                 "profile": [[0.062, 0.0], [0.078, 0.06], [0.082, 0.12], [0.076, 0.18], [0.058, 0.23]] }},
               "ops": [{{ "op": "move", "by": [0.0, "guard_y + 0.122", 0.0] }}] }},
            {{ "name": "lantern_flame_core", "material": "lantern_flame",
               "shape": {{ "op": "lathe", "segments": 16, "caps": true,
                 "profile": [[0.0, 0.0], [0.032, 0.03], [0.038, 0.07], [0.024, 0.12], [0.0, 0.165]] }},
               "ops": [{{ "op": "move", "by": [0.0, "guard_y + 0.145", 0.0] }}] }},
            {{ "name": "lantern_cage_struts", "material": "bronze_base",
               "shape": {{ "op": "sweep", "profile": {{ "sides": 8, "radius": 0.0085 }},
                 "path": [[0.078, 0.0, 0.0], [0.100, 0.055, 0.0], [0.105, 0.125, 0.0], [0.094, 0.195, 0.0], [0.068, 0.245, 0.0]],
                 "scales": [1.05, 0.95, 0.90, 0.95, 1.05], "caps": true, "smooth": 2 }},
               "ops": [{{ "op": "radial", "count": 6, "axis": [0, 1, 0] }}, {{ "op": "move", "by": [0.0, "guard_y + 0.115", 0.0] }}] }},
            {{ "name": "lantern_crown", "material": "bronze_trim",
               "shape": {{ "op": "lathe", "segments": 24, "caps": true,
                 "profile": [[0.082, 0.0], [0.092, 0.016], [0.074, 0.038], [0.052, 0.058], [0.036, 0.072]] }},
               "ops": [{{ "op": "move", "by": [0.0, "guard_y + 0.342", 0.0] }}] }},
            {{ "name": "buckler_mount", "material": "bronze_base",
               "shape": {{ "op": "box", "size": [0.14, 0.044, 0.044], "bevel": 0.006 }},
               "ops": [{{ "op": "rotate", "deg": [0, -24, 0] }}, {{ "op": "move", "by": [-0.105, "guard_y + 0.215", 0.038] }}] }},
            {{ "name": "buckler_dish", "material": "bronze_ornate", "texture": "bronze_patina_tex", "uv_scale": 0.22,
               "shape": {{ "op": "lathe", "segments": 32, "caps": true,
                 "profile": [[0.142, 0.0], [0.142, 0.012], [0.114, 0.026], [0.074, 0.038], [0.034, 0.044], [0.0, 0.046]] }},
               "ops": [{{ "op": "rotate", "deg": [90, 0, 0] }}, {{ "op": "rotate", "deg": [0, -26, 0] }}, {{ "op": "move", "by": [-0.168, "guard_y + 0.225", 0.068] }}] }},
            {{ "name": "buckler_outer_rim", "material": "bronze_trim",
               "shape": {{ "op": "torus", "radius": 0.140, "tube": 0.010, "segments": 32, "sides": 12 }},
               "ops": [{{ "op": "rotate", "deg": [90, 0, 0] }}, {{ "op": "move", "by": [0.0, 0.0, -0.004] }}, {{ "op": "rotate", "deg": [0, -26, 0] }}, {{ "op": "move", "by": [-0.168, "guard_y + 0.225", 0.068] }}] }},
            {{ "name": "buckler_inner_ring", "material": "bronze_trim",
               "shape": {{ "op": "torus", "radius": 0.092, "tube": 0.0052, "segments": 28, "sides": 10 }},
               "ops": [{{ "op": "rotate", "deg": [90, 0, 0] }}, {{ "op": "move", "by": [0.0, 0.0, 0.020] }}, {{ "op": "rotate", "deg": [0, -26, 0] }}, {{ "op": "move", "by": [-0.168, "guard_y + 0.225", 0.068] }}] }},
            {{ "name": "buckler_umbo_boss", "material": "bronze_trim",
               "shape": {{ "op": "lathe", "segments": 24, "caps": true,
                 "profile": [[0.054, 0.0], [0.050, 0.012], [0.038, 0.028], [0.020, 0.042], [0.0, 0.052]] }},
               "ops": [{{ "op": "rotate", "deg": [90, 0, 0] }}, {{ "op": "move", "by": [0.0, 0.0, 0.036] }}, {{ "op": "rotate", "deg": [0, -26, 0] }}, {{ "op": "move", "by": [-0.168, "guard_y + 0.225", 0.068] }}] }},
            {{ "name": "buckler_rivets", "material": "bronze_base",
               "shape": {{ "op": "sphere", "radius": 0.0078, "subdivisions": 2 }},
               "ops": [{{ "op": "move", "by": [0.118, 0.0, 0.022] }}, {{ "op": "radial", "count": 8, "axis": [0, 0, 1] }}, {{ "op": "rotate", "deg": [0, -26, 0] }}, {{ "op": "move", "by": [-0.168, "guard_y + 0.225", 0.068] }}] }},
            {{ "name": "halberd_cheek_mount", "material": "bronze_trim",
               "shape": {{ "op": "box", "size": [0.12, 0.056, 0.040], "bevel": 0.006 }},
               "ops": [{{ "op": "move", "by": [0.088, "guard_y + 0.208", 0.0] }}] }},
            {{ "name": "halberd_crescent_blade", "material": "forged_steel",
               "shape": {{ "op": "extrude", "height": 0.018, "bevel": 0.004,
                 "outline": {{ "points": [[0.0, -0.052], [0.072, -0.092], [0.158, -0.162], [0.198, -0.094], [0.214, 0.0], [0.198, 0.094], [0.158, 0.162], [0.072, 0.092], [0.0, 0.052]] }} }},
               "ops": [{{ "op": "rotate", "deg": [90, 0, 0] }}, {{ "op": "move", "by": [0.106, "guard_y + 0.236", 0.009] }}] }},
            {{ "name": "spear_tip_blade", "material": "forged_steel",
               "shape": {{ "op": "loft", "outline": [[0.0, 0.016], [0.044, 0.0], [0.0, -0.016], [-0.044, 0.0]],
                 "stations": [[1.00, 0.0], [0.78, 0.10], [0.50, 0.21], [0.24, 0.31], [0.03, 0.40]] }},
               "ops": [{{ "op": "move", "by": [0.0, "guard_y + 0.40", 0.0] }}] }}
          ]
        }}"##
    )
}
