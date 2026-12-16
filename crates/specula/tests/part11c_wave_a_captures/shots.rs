//! Renders the 5 high-resolution real RTX 4090 Vulkan visual showcase contact sheets +
//! `WAVE_A_SUMMARY.json` for M6 Part 11c Wave A cold `sight-skeptic` review and user presentation.

use crate::sheet::{fit_image, save_contact_sheet, Tile};
use crate::{assert_one_source_ok, write_file, RunningEngine, TempDir};
use specula_core::Json;
use specula_corpus::{Body, Sex};
use specula_exemplaria::{expand, library, Roles};
use specula_model::homo::forma::{self, BodyStyleOverrides};
use specula_model::homo::Homo;
use specula_model::math3;
use specula_model::Style;
use std::collections::BTreeMap;
use std::path::Path;

pub const WAVE_A_STYLE_JSON: &str = r##"{
  "style": "part11c_wave_a",
  "palette": {
    "skin_f3": "#d7a688",
    "skin_f5": "#6b432b",
    "lip_f5": "#582c24",
    "iris_hazel": "#5a4628",
    "iris_blue": "#3a628e",
    "iris_brown": "#2d1d12",
    "sapphire": "#2c56b8",
    "chestnut": "#58351e",
    "auburn": "#8c3a1e",
    "blonde": "#e4be64",
    "charcoal": "#181615"
  },
  "materials": {
    "skin": { "color": "#d7a688", "roughness": 0.60, "specular": 0.25, "micro_detail": { "preset": "skin", "size": 64, "seed": 7 }, "skin": { "preset": "fitzpatrick_3" } },
    "skin_parts": { "color": "#d7a688", "roughness": 0.62, "specular": 0.25, "micro_detail": { "preset": "skin", "size": 32, "seed": 7 } },
    "skin_male": { "color": "#cca082", "roughness": 0.62, "specular": 0.22, "micro_detail": { "preset": "skin", "size": 64, "seed": 11 }, "skin": { "preset": "fitzpatrick_3" } },
    "skin_male_parts": { "color": "#cca082", "roughness": 0.65, "specular": 0.22, "micro_detail": { "preset": "skin", "size": 32, "seed": 11 } },
    "skin_f5": { "color": "#6b432b", "roughness": 0.68, "specular": 0.16, "micro_detail": { "preset": "skin", "size": 64, "seed": 13 }, "skin": { "preset": "fitzpatrick_5" } },
    "skin_f5_parts": { "color": "#6b432b", "roughness": 0.68, "specular": 0.18, "micro_detail": { "preset": "skin", "size": 32, "seed": 13 } },
    "skin_anime": { "color": "#f2cdb4", "roughness": 0.54, "specular": 0.18, "skin": "anime" },
    "skin_anime_parts": { "color": "#f2cdb4", "roughness": 0.56, "specular": 0.20 },
    "hair_brown": { "color": "#58351e", "roughness": 0.44, "hair": { "sheen": 0.62, "anisotropy": 0.86 } },
    "hair_auburn": { "color": "#8c3a1e", "roughness": 0.42, "hair": { "sheen": 0.68, "anisotropy": 0.88 } },
    "hair_blonde": { "color": "#e4be64", "roughness": 0.36, "hair": { "sheen": 0.78, "anisotropy": 0.90 } },
    "hair_black": { "color": "#181615", "roughness": 0.68, "hair": { "sheen": 0.24, "anisotropy": 0.55 } },
    "hair_afro": { "color": "#161413", "roughness": 0.78, "hair": { "sheen": 0.18, "anisotropy": 0.42 } },
    "hair_anime": { "color": "#2c56b8", "roughness": 0.34, "hair": { "preset": "anime", "sheen": 0.85, "anisotropy": 0.92, "stylised_band": 1.0 } },
    "coat": { "color": "#8a7866", "roughness": 0.82, "specular": 0.22, "micro_detail": { "preset": "fur", "size": 32, "seed": 3 } },
    "mane": { "color": "#6a4828", "roughness": 0.64, "specular": 0.28, "hair": { "preset": "fur", "sheen": 0.55, "anisotropy": 0.80, "medulla_scatter": 0.50 } },
    "wolf_fringe": { "color": "#747068", "roughness": 0.82, "specular": 0.14, "hair": { "preset": "fur", "eumelanin": 0.0, "pheomelanin": 0.0, "sheen": 0.24, "anisotropy": 0.62, "medulla_scatter": 0.42 } },
    "horn": { "color": "#443d36", "roughness": 0.58, "specular": 0.30 },
    "accent": { "color": "#b49e84", "roughness": 0.76, "specular": 0.22 },
    "eye": { "color": "#c88e2c", "roughness": 0.14, "specular": 0.88 },
    "belly": { "color": "#baa890", "roughness": 0.78, "specular": 0.20 },
    "plumage": { "color": "#5c4a38", "roughness": 0.74, "specular": 0.24, "micro_detail": { "preset": "feathers", "size": 32, "seed": 5 } },
    "beak": { "color": "#c99a32", "roughness": 0.44, "specular": 0.35 },
    "scales": { "color": "#3d5a46", "roughness": 0.46, "specular": 0.36, "micro_detail": { "preset": "scales", "size": 32, "seed": 9 } },
    "membrane": { "color": "#563b36", "roughness": 0.66, "specular": 0.24 },
    "claws": { "color": "#3c3228", "roughness": 0.48, "specular": 0.32 },
    "teeth": { "color": "#e2dcc8", "roughness": 0.32, "specular": 0.45 }
  },
  "roles": {
    "body": "coat", "fur": "coat", "pelt": "coat", "skin": "skin", "hide": "coat",
    "scale": "scales", "wing": "membrane", "wing_membrane": "membrane", "claw": "claws",
    "hoof": "horn", "talon": "claws", "feather": "plumage", "primary": "plumage",
    "trim": "accent", "crest": "mane", "tail": "mane", "underside": "belly"
  }
}"##;

fn v3(p: [f64; 3]) -> Json {
    Json::arr([Json::from(p[0]), Json::from(p[1]), Json::from(p[2])])
}

fn frame_args(eye: [f64; 3], target: [f64; 3], fov: f64, w: u32, h: u32) -> Json {
    Json::obj([
        ("eye", v3(eye)),
        ("target", v3(target)),
        ("fov_y_deg", Json::from(fov)),
        ("width", Json::from(w)),
        ("height", Json::from(h)),
    ])
}

fn spawn_model(eng: &mut RunningEngine, name: &str, recipe: &str, pos: [f64; 3], rot_y: f64, anim: Option<Json>) {
    let mut fields = vec![
        ("name", Json::from(name)),
        ("shape", Json::from("model")),
        ("recipe", Json::from(recipe)),
        ("position", v3(pos)),
        ("rotation_deg", v3([0.0, rot_y, 0.0])),
    ];
    if let Some(a) = anim {
        fields.push(("anim", a));
    }
    eng.ok("world_spawn", Json::obj(fields));
}

#[allow(clippy::too_many_arguments)]
pub fn human_recipe_json(
    name: &str,
    sex: &str,
    mat: &str,
    anime: bool,
    full_expr: bool,
    hands: bool,
    surface_tier: Option<&str>,
    atlas_size: Option<u32>,
    colors_json: Option<&str>,
    hair: Option<(&str, &str, &str)>,
) -> String {
    let style_kv = if anime { r#", "style": "anime""# } else { "" };
    let expr_kv = if full_expr { r#", "expressions_full": true"# } else { "" };
    let hands_kv = if hands { r#", "hands": true"# } else { "" };
    let tier_kv = surface_tier.map_or(String::new(), |t| format!(r#", "surface_tier": "{t}""#));
    let sz_kv = atlas_size.map_or(String::new(), |s| format!(r#", "atlas_size": {s}"#));
    let col_kv = colors_json.map_or(String::new(), |c| format!(r#", "colors": {c}"#));
    let hair_part = match hair {
        Some((hmat, hshape, extra)) => format!(
            r#",
    {{ "name": "hair", "material": "{hmat}", "shape": {hshape} }}{extra}"#
        ),
        None => String::new(),
    };
    format!(
        r##"{{
  "recipe": 1,
  "name": "{name}",
  "lods": [],
  "rig": {{ "homo": {{ "sex": "{sex}"{style_kv}{expr_kv}{hands_kv} }} }},
  "parts": [
    {{ "name": "body", "material": "{mat}", "shape": {{ "op": "homo_body", "sex": "{sex}", "subdiv": 1{style_kv}{expr_kv}{hands_kv}{tier_kv}{sz_kv}{col_kv} }} }}{hair_part}
  ]
}}"##
    )
}

fn expand_creature(proj: &Path, kind: &str, suffix: &str, surface_tier: &str, add_fringe: bool, style: &Style) -> (String, [[f32; 3]; 2]) {
    struct StyleRoles<'a>(&'a Style);
    impl Roles for StyleRoles<'_> {
        fn preset(&self, role: &str, hint: &str) -> Result<String, String> {
            if self.0.materials.contains_key(role) {
                return Ok(role.to_owned());
            }
            if let Ok(mapped) = self.0.role(role, Some(hint)) {
                return Ok(mapped.to_owned());
            }
            Ok("coat".to_owned())
        }
    }
    let entry = library::entry(kind).unwrap_or_else(|| panic!("missing kind {kind}"));
    let mut resolved = entry.resolved().expect("resolve kind");
    // Use each species' authentic anatomical palette (crimson dragon, golden lion, dark eagle,
    // bay horse, silvery-grey wolf) and realistic amber-gold creature irises instead of black dots.
    resolved.kind.use_kind_colors = true;
    resolved.kind.colors.entry("eye".into()).or_insert_with(|| "#c88e2c".into());
    if kind == "grey_wolf" {
        // Deeper timber-wolf grey dorsal saddle + warm-grey underside for realistic coat-atlas depth.
        resolved.kind.colors.insert("coat".into(), "#5c5852".into());
        resolved.kind.colors.insert("underside".into(), "#a6a096".into());
    }
    let exp = expand(&resolved, Some(1), &StyleRoles(style), kind).expect("expand kind");
    let mut rj = Json::parse(&exp.recipe).expect("parse expanded recipe");
    if let Json::Obj(fields) = &mut rj {
        if let Some((_, Json::Arr(parts))) = fields.iter_mut().find(|(k, _)| k == "parts") {
            for p in parts.iter_mut() {
                if let Json::Obj(pfields) = p {
                    if let Some((_, sh)) = pfields.iter_mut().find(|(k, _)| k == "shape") {
                        if sh.get("op").and_then(Json::as_str) == Some("body_plan") {
                            sh.set("surface_tier", Json::from(surface_tier));
                            if surface_tier == "atlas" {
                                sh.set("atlas_size", Json::from(512));
                            }
                        }
                    }
                }
            }
            if add_fringe {
                parts.push(Json::obj([
                    ("name", Json::from("coat_fringe")),
                    ("material", Json::from("wolf_fringe")),
                    (
                        "shape",
                        Json::obj([
                            ("op", Json::from("pilus")),
                            ("style", Json::from("coat_fringe")),
                            ("host", Json::from("body")),
                            ("dye", Json::from("#78746c")),
                            ("eumelanin", Json::from(0.20)),
                            ("pheomelanin", Json::from(0.05)),
                            ("density", Json::from(1.2)),
                            ("length", Json::from(0.068)),
                            ("lod", Json::from(0)),
                            ("seed", Json::from(19)),
                        ]),
                    ),
                ]));
            }
        }
    }
    rj.set("lods", Json::arr(Vec::<Json>::new()));
    let rel = format!("recipes/creature_{kind}_{suffix}.json");
    let txt = rj.to_pretty();
    write_file(proj, &format!("assets/{rel}"), &txt);
    let model = specula_model::build(&txt, &specula_model::BuildParams::new(style)).expect("build creature bounds");
    (rel, [model.bounds.min, model.bounds.max])
}

fn qaxis(axis: [f32; 3], deg: f32) -> [f32; 4] {
    let a = math3::normalize(axis);
    let half = deg.to_radians() * 0.5;
    let s = half.sin();
    [a[0] * s, a[1] * s, a[2] * s, half.cos()]
}

fn qmul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn q_to_euler_xyz_deg(q: [f32; 4]) -> [f64; 3] {
    let [x, y, z, w] = q;
    let sinr_cosp = 2.0 * (w * x + y * z);
    let cosr_cosp = 1.0 - 2.0 * (x * x + y * y);
    let rx = sinr_cosp.atan2(cosr_cosp);
    let sinp = (2.0 * (w * y - z * x)).clamp(-1.0, 1.0);
    let ry = sinp.asin();
    let siny_cosp = 2.0 * (w * z + x * y);
    let cosy_cosp = 1.0 - 2.0 * (y * y + z * z);
    let rz = siny_cosp.atan2(cosy_cosp);
    [f64::from(rx.to_degrees()), f64::from(ry.to_degrees()), f64::from(rz.to_degrees())]
}

/// Writes the 71-bone female hand showcase recipe + verified quaternion-derived hand clips
/// (`rest`, `power_fist`, `thumb_pinch`, `index_point`) using `BuiltBody::hand_l`'s exact axes,
/// validated via `specula_anim::AnimSet::load`, returning `(hand_eye, hand_target)` framing the
/// palm & fingers broadly.
fn write_71_bone_hand_fixture(proj: &Path, style: &Style) -> ([f64; 3], [f64; 3]) {
    let rec_txt = human_recipe_json("hero_71b_hands", "female", "skin", false, true, true, Some("atlas"), Some(512), None, None);
    write_file(proj, "assets/recipes/hero_71b_hands.json", &rec_txt);
    let model = specula_model::build(&rec_txt, &specula_model::BuildParams::new(style)).expect("build 71b hand model");
    let rig = model.rig.as_ref().expect("71b rig");
    let skel = specula_anim::Skeleton::from_rig(rig).expect("71b skeleton");

    let body = Body::typical(Sex::Female);
    let man = Homo::new(&body, &specula_model::homo::SHAPING);
    let bstyle = BodyStyleOverrides::default().with_expressions_full(true).with_hands(true);
    let built = forma::build_styled(&man, 0, &bstyle).expect("71b female hand frame");
    let hl = &built.hand_l;
    let radial = math3::normalize([hl.radial[0] as f32, hl.radial[1] as f32, hl.radial[2] as f32]);
    let palmar = math3::normalize([hl.palmar[0] as f32, hl.palmar[1] as f32, hl.palmar[2] as f32]);
    let distal = math3::normalize([hl.distal[0] as f32, hl.distal[1] as f32, hl.distal[2] as f32]);
    // Curl axis: rotating a distal vector by +angle around `cross(distal, palmar)` sweeps fingertips
    // inward into the palm! Verify sign with `cross(curl, distal) · palmar > 0`.
    let raw_curl = math3::normalize(math3::cross(distal, palmar));
    let curl = if math3::dot(math3::cross(raw_curl, distal), palmar) >= 0.0 {
        raw_curl
    } else {
        [-raw_curl[0], -raw_curl[1], -raw_curl[2]]
    };
    let raw_thumb = math3::normalize(math3::cross(radial, palmar));
    let thumb_ax = if math3::dot(math3::cross(raw_thumb, radial), palmar) >= 0.0 {
        raw_thumb
    } else {
        [-raw_thumb[0], -raw_thumb[1], -raw_thumb[2]]
    };

    // Slight wrist/forearm supination so the left palm presents cleanly to the front-oblique camera.
    let present_arm = vec![
        ("upperarm_l".to_owned(), qaxis([1.0, 0.0, 0.0], -18.0)),
        ("forearm_l".to_owned(), qmul(qaxis([1.0, 0.0, 0.0], -35.0), qaxis([0.0, 1.0, 0.0], 25.0))),
    ];

    let make_clip = |name: &str, bones: &[(String, [f32; 4])]| -> Json {
        let mut tracks = Vec::with_capacity(bones.len());
        for (bname, q) in bones {
            let qv = Json::arr([Json::from(f64::from(q[0])), Json::from(f64::from(q[1])), Json::from(f64::from(q[2])), Json::from(f64::from(q[3]))]);
            tracks.push(Json::obj([
                ("bone", Json::from(bname.as_str())),
                ("channel", Json::from("rotation")),
                ("interp", Json::from("linear")),
                ("times", Json::arr([Json::from(0.0), Json::from(1.0)])),
                ("values", Json::arr([qv.clone(), qv])),
            ]));
        }
        Json::obj([
            ("name", Json::from(name)),
            ("kind", Json::from("clip")),
            ("duration", Json::from(1.0)),
            ("loop", Json::from("once")),
            ("tracks", Json::arr(tracks)),
        ])
    };

    let rest_bones = present_arm.clone();

    let mut fist_bones = present_arm.clone();
    for d in ["index", "middle", "ring", "pinky"] {
        for (s, deg) in [("1", 62.0f32), ("2", 78.0), ("3", 52.0)] {
            fist_bones.push((format!("{d}_{s}_l"), qaxis(curl, deg)));
        }
    }
    for (s, deg) in [("1", 34.0f32), ("2", 42.0), ("3", 36.0)] {
        fist_bones.push((format!("thumb_{s}_l"), qaxis(thumb_ax, deg)));
    }

    let mut pinch_bones = present_arm.clone();
    for (s, deg) in [("1", 30.0f32), ("2", 34.0), ("3", 28.0)] {
        pinch_bones.push((format!("thumb_{s}_l"), qaxis(thumb_ax, deg)));
    }
    for (s, deg) in [("1", 40.0f32), ("2", 54.0), ("3", 34.0)] {
        pinch_bones.push((format!("index_{s}_l"), qaxis(curl, deg)));
    }
    for d in ["middle", "ring", "pinky"] {
        for (s, deg) in [("1", 12.0f32), ("2", 16.0), ("3", 10.0)] {
            pinch_bones.push((format!("{d}_{s}_l"), qaxis(curl, deg)));
        }
    }

    let mut point_bones = present_arm.clone();
    for d in ["middle", "ring", "pinky"] {
        for (s, deg) in [("1", 64.0f32), ("2", 80.0), ("3", 50.0)] {
            point_bones.push((format!("{d}_{s}_l"), qaxis(curl, deg)));
        }
    }
    for (s, deg) in [("1", 28.0f32), ("2", 32.0), ("3", 24.0)] {
        point_bones.push((format!("thumb_{s}_l"), qaxis(thumb_ax, deg)));
    }

    let anims = Json::obj([
        ("anims", Json::from(1)),
        ("rig", Json::from("hero_71b_hands")),
        (
            "clips",
            Json::arr([
                make_clip("rest", &rest_bones),
                make_clip("power_fist", &fist_bones),
                make_clip("thumb_pinch", &pinch_bones),
                make_clip("index_point", &point_bones),
            ]),
        ),
    ]);
    let anims_txt = anims.to_pretty();
    let set = specula_anim::AnimSet::load(&anims_txt, skel).expect("valid 71b hand AnimSet");
    // Evaluate posed left palm center at t = 0 on `rest` so camera frames the presented hand dead-center!
    let rest_id = set.id("rest").expect("rest clip");
    let mut anim = specula_anim::Animator::new(&set, rest_id);
    anim.evaluate(&set);
    let mut posed_mats = Vec::new();
    let mut skin_mats = Vec::new();
    anim.skin(&set, &mut posed_mats, &mut skin_mats);
    let hand_idx = rig.find("hand_l").expect("hand_l bone");
    let mid_idx = rig.find("middle_2_l").expect("middle_2_l bone");
    let p_h = posed_mats[hand_idx].apply_point([0.0; 3]);
    let p_m = posed_mats[mid_idx].apply_point([0.0; 3]);
    let tgt = [
        0.5 * f64::from(p_h[0] + p_m[0]),
        0.5 * f64::from(p_h[1] + p_m[1]),
        0.5 * f64::from(p_h[2] + p_m[2]),
    ];
    // Position camera obliquely facing the posed palm & curling fingers.
    let palm_dir = math3::normalize(posed_mats[hand_idx].apply_vector(palmar));
    let rad_dir = math3::normalize(posed_mats[hand_idx].apply_vector(radial));
    let cam_dir = math3::normalize([
        palm_dir[0] * 0.72 + rad_dir[0] * 0.35 + 0.15,
        palm_dir[1] * 0.72 + rad_dir[1] * 0.35 + 0.18,
        palm_dir[2] * 0.72 + rad_dir[2] * 0.35 + 0.55,
    ]);
    let eye = [
        tgt[0] + f64::from(cam_dir[0]) * 0.41,
        tgt[1] + f64::from(cam_dir[1]) * 0.41,
        tgt[2] + f64::from(cam_dir[2]) * 0.41,
    ];
    write_file(proj, "assets/anims/hero_71b_hands.json", &anims_txt);
    let _ = q_to_euler_xyz_deg;
    (eye, tgt)
}

pub fn run_wave_a_showcase(out_dir: &Path) {
    let tmp = TempDir::new("showcase");
    let proj = tmp.path().join("proj");
    write_file(
        &proj,
        "specula.project.json",
        r#"{"schema": "specula.project.v1", "name": "part11c_wave_a", "assets": "assets"}"#,
    );
    write_file(&proj, "assets/style.json", WAVE_A_STYLE_JSON);
    let style = Style::parse(WAVE_A_STYLE_JSON).expect("wave a style");

    // 1. Before (Parts) vs After (Atlas + SSS + Eye Atlas + Feathered Hair Cards) humans.
    let f5_cols = r##"{"skin":"skin_f5","lip":"lip_f5","iris":"iris_brown"}"##;
    let f3_cols = r##"{"iris":"iris_hazel"}"##;
    let m3_cols = r##"{"iris":"iris_blue"}"##;
    let brows_f = r#", {"name":"brows","material":"hair_brown","shape":{"op":"pilus","style":"brows","host":"body","dye":"chestnut","lod":0,"seed":23}}, {"name":"lashes","material":"hair_black","shape":{"op":"pilus","style":"lashes","host":"body","dye":"charcoal","eumelanin":8.0,"lod":0,"seed":24}}"#;
    let brows_f_solid = r#", {"name":"brows","material":"hair_brown","shape":{"op":"pilus","style":"brows","host":"body","dye":"chestnut","cards":false,"lod":0,"seed":23}}, {"name":"lashes","material":"hair_black","shape":{"op":"pilus","style":"lashes","host":"body","dye":"charcoal","eumelanin":8.0,"cards":false,"lod":0,"seed":24}}"#;
    let brows_dark = r#", {"name":"brows","material":"hair_black","shape":{"op":"pilus","style":"brows","host":"body","dye":"charcoal","eumelanin":8.0,"lod":0,"seed":56}}, {"name":"lashes","material":"hair_black","shape":{"op":"pilus","style":"lashes","host":"body","dye":"charcoal","eumelanin":8.0,"lod":0,"seed":57}}"#;
    let brows_dark_solid = r#", {"name":"brows","material":"hair_black","shape":{"op":"pilus","style":"brows","host":"body","dye":"charcoal","eumelanin":8.0,"cards":false,"lod":0,"seed":56}}, {"name":"lashes","material":"hair_black","shape":{"op":"pilus","style":"lashes","host":"body","dye":"charcoal","eumelanin":8.0,"cards":false,"lod":0,"seed":57}}"#;
    let brows_anime = r#", {"name":"brows","material":"hair_anime","shape":{"op":"pilus","style":"brows","host":"body","morph":"anime","dye":"sapphire","lod":0,"seed":67}}, {"name":"lashes","material":"hair_black","shape":{"op":"pilus","style":"lashes","host":"body","morph":"anime","dye":"charcoal","eumelanin":8.0,"lod":0,"seed":68}}"#;
    let beard_m = r#", {"name":"beard","material":"hair_brown","shape":{"op":"pilus","style":"full_beard","host":"body","dye":"chestnut","lod":0,"seed":78}}, {"name":"brows","material":"hair_brown","shape":{"op":"pilus","style":"brows","host":"body","dye":"chestnut","lod":0,"seed":79}}"#;

    let recipes: Vec<(&str, String)> = vec![
        ("male_parts", human_recipe_json("male_parts", "male", "skin_male_parts", false, true, false, Some("parts"), None, Some(m3_cols), Some(("hair_brown", r#"{"op":"pilus","style":"short_crop","host":"body","dye":"chestnut","cards":false,"lod":0,"seed":11}"#, "")))),
        ("male_atlas", human_recipe_json("male_atlas", "male", "skin_male", false, true, false, Some("atlas"), Some(512), Some(m3_cols), Some(("hair_brown", r#"{"op":"pilus","style":"short_crop","host":"body","dye":"chestnut","lod":0,"seed":11}"#, "")))),
        ("female_parts", human_recipe_json("female_parts", "female", "skin_parts", false, true, false, Some("parts"), None, Some(f3_cols), Some(("hair_auburn", r#"{"op":"pilus","style":"shoulder_layered","host":"body","dye":"auburn","cards":false,"lod":0,"seed":22}"#, brows_f_solid)))),
        ("female_atlas", human_recipe_json("female_atlas", "female", "skin", false, true, false, Some("atlas"), Some(512), Some(f3_cols), Some(("hair_auburn", r#"{"op":"pilus","style":"shoulder_layered","host":"body","dye":"auburn","lod":0,"seed":22}"#, brows_f)))),
        ("f5_parts", human_recipe_json("f5_parts", "female", "skin_f5_parts", false, true, false, Some("parts"), None, Some(f5_cols), Some(("hair_afro", r#"{"op":"pilus","style":"curly_afro","host":"body","dye":"charcoal","eumelanin":8.0,"curl":"VIII","cards":false,"lod":0,"seed":55}"#, brows_dark_solid)))),
        ("f5_atlas", human_recipe_json("f5_atlas", "female", "skin_f5", false, true, false, Some("atlas"), Some(512), Some(f5_cols), Some(("hair_afro", r#"{"op":"pilus","style":"curly_afro","host":"body","dye":"charcoal","eumelanin":8.0,"curl":"VIII","lod":0,"seed":55}"#, brows_dark)))),
        ("anime_parts", human_recipe_json("anime_parts", "female", "skin_anime_parts", true, true, false, Some("parts"), None, None, Some(("hair_anime", r#"{"op":"pilus","style":"anime_layered","host":"body","morph":"anime","dye":"sapphire","lod":0,"seed":66}"#, brows_anime)))),
        ("anime_atlas", human_recipe_json("anime_atlas", "female", "skin_anime", true, true, false, Some("atlas"), Some(512), None, Some(("hair_anime", r#"{"op":"pilus","style":"anime_layered","host":"body","morph":"anime","dye":"sapphire","lod":0,"seed":66}"#, brows_anime)))),
        // 1024² portrait showcase recipes.
        ("portrait_bob_1024", human_recipe_json("portrait_bob_1024", "female", "skin", false, true, false, Some("atlas"), Some(1024), Some(f3_cols), Some(("hair_auburn", r#"{"op":"pilus","style":"bob","host":"body","part":"center","dye":"auburn","lod":0,"seed":22}"#, brows_f)))),
        ("portrait_long_1024", human_recipe_json("portrait_long_1024", "female", "skin", false, true, false, Some("atlas"), Some(1024), Some(m3_cols), Some(("hair_blonde", r#"{"op":"pilus","style":"long_layered","host":"body","dye":"blonde","length":0.36,"lod":0,"seed":33}"#, brows_f)))),
        ("portrait_male_beard_1024", human_recipe_json("portrait_male_beard_1024", "male", "skin_male", false, true, false, Some("atlas"), Some(1024), Some(m3_cols), Some(("hair_brown", r#"{"op":"pilus","style":"short_crop","host":"body","dye":"chestnut","lod":0,"seed":77}"#, beard_m)))),
        // Synthetic multi-anomaly diagnostic fixture (recessed eyes + shifted scalp hair gap) to
        // verify `picture.auto_closeups=4` packs a real multi-tile 1+K contact sheet!
        (
            "diag_auto_closeups",
            r##"{
  "recipe": 1,
  "name": "diag_auto_closeups",
  "lods": [],
  "rig": { "homo": { "sex": "female", "expressions_full": true, "overrides": { "torso_hips": 1.75 } } },
  "parts": [
    { "name": "body", "material": "skin", "shape": { "op": "homo_body", "sex": "female", "subdiv": 1, "expressions_full": true, "surface_tier": "atlas", "atlas_size": 512, "overrides": { "torso_hips": 1.75 } } },
    { "name": "hair", "material": "hair_auburn", "shape": { "op": "pilus", "style": "bob", "host": "body", "dye": "auburn", "lod": 0, "seed": 22 }, "ops": [{ "op": "move", "by": [0.0, 0.045, 0.0] }] }
  ]
}"##.to_owned(),
        ),
    ];
    for (name, text) in &recipes {
        write_file(&proj, &format!("assets/recipes/{name}.json"), text);
    }

    let (hand_eye, hand_tgt) = write_71_bone_hand_fixture(&proj, &style);

    // Creatures (parts vs atlas + coat_fringe).
    let mut c_meta: BTreeMap<String, (String, [[f32; 3]; 2])> = BTreeMap::new();
    c_meta.insert("wolf_parts".into(), expand_creature(&proj, "grey_wolf", "parts", "parts", false, &style));
    c_meta.insert("wolf_atlas".into(), expand_creature(&proj, "grey_wolf", "atlas", "atlas", true, &style));
    c_meta.insert("lion_atlas".into(), expand_creature(&proj, "lion", "atlas", "atlas", false, &style));
    c_meta.insert("horse_atlas".into(), expand_creature(&proj, "horse", "atlas", "atlas", false, &style));
    c_meta.insert("eagle_atlas".into(), expand_creature(&proj, "eagle", "atlas", "atlas", false, &style));
    c_meta.insert("dragon_atlas".into(), expand_creature(&proj, "dragon", "atlas", "atlas", false, &style));

    let Some(mut eng) = RunningEngine::start(tmp.path(), &proj) else {
        panic!("Vulkan GPU required for SPECULA_PART11C_WAVE_A_CAPTURES");
    };
    eng.setup_studio_env();
    eng.spawn_studio_lights_and_floor();

    let mut summary_sheets = Vec::new();

    // =========================================================================
    // SHEET 01: Before (Parts) vs After (Wave A Atlas + SSS + Eye Atlas + Cards)
    // =========================================================================
    {
        let mut tiles = Vec::new();
        let shots: &[(&str, &str, [f64; 3], [f64; 3])] = &[
            ("BEFORE: MALE P50 (PARTS)", "recipes/male_parts.json", [0.42, 1.00, 2.38], [0.0, 0.90, 0.0]),
            ("BEFORE: FEMALE P50 (PARTS)", "recipes/female_parts.json", [0.38, 0.94, 2.26], [0.0, 0.85, 0.0]),
            ("BEFORE: FITZPATRICK V (PARTS)", "recipes/f5_parts.json", [0.38, 0.94, 2.26], [0.0, 0.85, 0.0]),
            ("BEFORE: ANIME FEMALE (PARTS)", "recipes/anime_parts.json", [0.38, 0.96, 2.30], [0.0, 0.86, 0.0]),
            ("AFTER: MALE ATLAS+SSS+CARDS", "recipes/male_atlas.json", [0.42, 1.00, 2.38], [0.0, 0.90, 0.0]),
            ("AFTER: FEMALE ATLAS+SSS+CARDS", "recipes/female_atlas.json", [0.38, 0.94, 2.26], [0.0, 0.85, 0.0]),
            ("AFTER: FITZ V ATLAS+F5 SSS+CARDS", "recipes/f5_atlas.json", [0.38, 0.94, 2.26], [0.0, 0.85, 0.0]),
            ("AFTER: ANIME ATLAS+ANIME SSS", "recipes/anime_atlas.json", [0.38, 0.96, 2.30], [0.0, 0.86, 0.0]),
        ];
        for &(lbl, rec, eye, tgt) in shots {
            eng.delete_if_exists("subject");
            spawn_model(&mut eng, "subject", rec, [0.0, 0.0, 0.0], 0.0, None);
            let (_, img) = eng.render_frame(frame_args(eye, tgt, 40.0, 480, 620));
            tiles.push(Tile { label: lbl.into(), image: img });
        }
        let (w, h) = save_contact_sheet(
            &out_dir.join("wave_a_01_before_vs_after_human_realism.png"),
            "WAVE A 01: BEFORE (PARTS) VS AFTER (512 ATLAS + SKIN SSS + EYE ATLAS + HAIR CARDS)",
            4,
            &tiles,
        )
        .expect("save wave_a_01");
        summary_sheets.push(Json::obj([("file", Json::from("wave_a_01_before_vs_after_human_realism.png")), ("w", Json::from(w)), ("h", Json::from(h))]));
    }

    // =========================================================================
    // SHEET 02: Close-Up Portraits — Skin Pores/SSS, Radial Iris, Feathered Hair Cards
    // =========================================================================
    {
        let mut tiles = Vec::new();
        type PortraitShot<'a> = (&'a str, &'a str, [f64; 3], [f64; 3], f64);
        let shots: &[PortraitShot<'_>] = &[
            ("FEMALE BOB (1024 ATLAS+SSS+CARDS)", "recipes/portrait_bob_1024.json", [0.10, 1.54, 0.68], [0.0, 1.51, 0.04], 24.0),
            ("FEMALE LONG BLONDE 3/4 (SSS+CARDS)", "recipes/portrait_long_1024.json", [0.36, 1.55, 0.60], [0.0, 1.49, 0.02], 26.0),
            ("MALE BEARD+CROP (1024 ATLAS+CARDS)", "recipes/portrait_male_beard_1024.json", [-0.14, 1.65, 0.72], [0.0, 1.62, 0.04], 24.0),
            ("FITZPATRICK V AFRO (F5 SSS+CARDS)", "recipes/f5_atlas.json", [0.12, 1.54, 0.70], [0.0, 1.51, 0.04], 25.0),
            ("MACRO EYES/LIPS/PORES (1024 ATLAS)", "recipes/portrait_bob_1024.json", [0.04, 1.505, 0.48], [0.0, 1.495, 0.05], 21.0),
            ("ANIME FEMALE (ATLAS+ANIME SSS)", "recipes/anime_atlas.json", [0.10, 1.56, 0.76], [0.0, 1.53, 0.04], 25.0),
        ];
        for &(lbl, rec, eye, tgt, fov) in shots {
            eng.delete_if_exists("subject");
            spawn_model(&mut eng, "subject", rec, [0.0, 0.0, 0.0], 0.0, None);
            let (_, img) = eng.render_frame(frame_args(eye, tgt, fov, 540, 540));
            tiles.push(Tile { label: lbl.into(), image: img });
        }
        let (w, h) = save_contact_sheet(
            &out_dir.join("wave_a_02_faces_eyes_hair_cards_closeup.png"),
            "WAVE A 02: CLOSE-UP PORTRAITS (1024 SKIN ATLAS, SSS, RADIAL IRIS & HAIR CARDS)",
            3,
            &tiles,
        )
        .expect("save wave_a_02");
        summary_sheets.push(Json::obj([("file", Json::from("wave_a_02_faces_eyes_hair_cards_closeup.png")), ("w", Json::from(w)), ("h", Json::from(h))]));
    }

    // =========================================================================
    // SHEET 03: 71-Bone Articulated Hands (Rest, Fist, Pinch, Point + Skeleton Overlay)
    // =========================================================================
    {
        let mut tiles = Vec::new();
        let mut pose_imgs = Vec::new();
        for &(lbl, clip) in &[
            ("71B HAND: REST NEUTRAL", "rest"),
            ("71B HAND: POWER FIST", "power_fist"),
            ("71B HAND: OPPOSED-THUMB PINCH", "thumb_pinch"),
        ] {
            eng.delete_if_exists("subject");
            spawn_model(
                &mut eng,
                "subject",
                "recipes/hero_71b_hands.json",
                [0.0, 0.0, 0.0],
                0.0,
                Some(Json::obj([("clip", Json::from(clip)), ("speed", Json::from(0.0))])),
            );
            let (_, img) = eng.render_frame(frame_args(hand_eye, hand_tgt, 26.0, 520, 520));
            pose_imgs.push(img.rgba.clone());
            tiles.push(Tile { label: lbl.into(), image: img });
        }
        // Assert genuine visible deformation between `rest` and `power_fist` / `thumb_pinch`.
        let diff_pct = |a: &[u8], b: &[u8]| -> f64 {
            let changed = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()).filter(|(p, q)| {
                p[0].abs_diff(q[0]) > 10 || p[1].abs_diff(q[1]) > 10 || p[2].abs_diff(q[2]) > 10
            }).count();
            (changed as f64 / (a.len() / 4).max(1) as f64) * 100.0
        };
        assert!(diff_pct(&pose_imgs[0], &pose_imgs[1]) > 0.5, "power_fist must visibly deform fingers vs rest");
        assert!(diff_pct(&pose_imgs[0], &pose_imgs[2]) > 0.3, "thumb_pinch must visibly deform fingers vs rest");
        // Tile 4: Index Point + 15-bone hand skeleton overlay via sight_nodes (region="hand_l").
        eng.delete_if_exists("subject");
        spawn_model(
            &mut eng,
            "subject",
            "recipes/hero_71b_hands.json",
            [0.0, 0.0, 0.0],
            0.0,
            Some(Json::obj([("clip", Json::from("index_point")), ("speed", Json::from(0.0))])),
        );
        let (hj, himg) = eng.render_nodes(Json::obj([
            ("recipe", Json::from("recipes/hero_71b_hands.json")),
            ("zoom", Json::from("region")),
            ("region", Json::from("hand_l")),
            ("eye", v3(hand_eye)),
            ("target", v3(hand_tgt)),
            ("fov_y_deg", Json::from(26.0)),
            ("width", Json::from(520)),
            ("height", Json::from(520)),
            ("show_skeleton", Json::from(true)),
            ("live_pose", Json::from(true)),
            ("picture", Json::obj([("entity", Json::from("/subject")), ("form", Json::from("world")), ("labels", Json::from("short"))])),
        ]));
        assert_one_source_ok(&hj, "71b hand_l overlay");
        tiles.push(Tile { label: "71B HAND: INDEX POINT + 15-BONE RIG".into(), image: himg });

        let (w, h) = save_contact_sheet(
            &out_dir.join("wave_a_03_71bone_articulated_hands.png"),
            "WAVE A 03: 71-BONE ARTICULATED HANDS (REST, POWER FIST, PINCH, POINT + SKELETON)",
            4,
            &tiles,
        )
        .expect("save wave_a_03");
        summary_sheets.push(Json::obj([("file", Json::from("wave_a_03_71bone_articulated_hands.png")), ("w", Json::from(w)), ("h", Json::from(h))]));
    }

    // =========================================================================
    // SHEET 04: Creatures — Parts vs Atlas Coat + ORM AO + Layered Fur/Mane Cards
    // =========================================================================
    {
        let mut tiles = Vec::new();
        let shots: &[(&str, &str)] = &[
            ("BEFORE: GREY WOLF (PARTS)", "wolf_parts"),
            ("AFTER: WOLF ATLAS + COAT_FRINGE", "wolf_atlas"),
            ("LION: ATLAS + FEATHERED MANE CARDS", "lion_atlas"),
            ("HORSE: ATLAS + FEATHERED MANE", "horse_atlas"),
            ("EAGLE: FEATHER ATLAS + GLOSSY EXTRAS", "eagle_atlas"),
            ("DRAGON: SCALE ATLAS + GLOSSY EXTRAS", "dragon_atlas"),
        ];
        for &(lbl, key) in shots {
            let (rel, [lo, hi]) = &c_meta[key];
            let c = [0.5 * f64::from(lo[0] + hi[0]), 0.5 * f64::from(lo[1] + hi[1]), 0.5 * f64::from(lo[2] + hi[2])];
            let ext = f64::from((hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2])).max(0.6);
            let eye = [c[0] + ext * 1.15, c[1] + ext * 0.42, c[2] + ext * 1.10];
            eng.delete_if_exists("subject");
            spawn_model(&mut eng, "subject", rel, [0.0, 0.0, 0.0], 0.0, None);
            let (_, img) = eng.render_frame(frame_args(eye, c, 36.0, 540, 460));
            tiles.push(Tile { label: lbl.into(), image: img });
        }
        let (w, h) = save_contact_sheet(
            &out_dir.join("wave_a_04_creatures_coat_atlas_and_fur_cards.png"),
            "WAVE A 04: CREATURES (PARTS VS COAT ATLAS, ORM AO, GLOSSY EXTRAS & FUR/MANE CARDS)",
            3,
            &tiles,
        )
        .expect("save wave_a_04");
        summary_sheets.push(Json::obj([("file", Json::from("wave_a_04_creatures_coat_atlas_and_fur_cards.png")), ("w", Json::from(w)), ("h", Json::from(h))]));
    }

    // =========================================================================
    // SHEET 05: Semantic Map Zoom (macro -> face -> eyes) + Auto-Closeups Contact Sheet
    // =========================================================================
    {
        let mut tiles = Vec::new();
        eng.delete_if_exists("subject");
        spawn_model(&mut eng, "subject", "recipes/portrait_bob_1024.json", [0.0, 0.0, 0.0], 0.0, None);

        let (j_macro, img_macro) = eng.render_nodes(Json::obj([
            ("recipe", Json::from("recipes/portrait_bob_1024.json")),
            ("zoom", Json::from("macro")),
            ("show_skeleton", Json::from(true)),
            ("show_calipers", Json::from(true)),
            ("width", Json::from(560)),
            ("height", Json::from(560)),
            ("picture", Json::obj([("entity", Json::from("/subject")), ("form", Json::from("clay")), ("labels", Json::from("short"))])),
        ]));
        assert_one_source_ok(&j_macro, "zoom=macro");
        tiles.push(Tile { label: "SEMANTIC ZOOM: MACRO (AUTO-FRAMED)".into(), image: img_macro });

        let (j_face, img_face) = eng.render_nodes(Json::obj([
            ("recipe", Json::from("recipes/portrait_bob_1024.json")),
            ("zoom", Json::from("region")),
            ("region", Json::from("face")),
            ("show_skeleton", Json::from(true)),
            ("show_calipers", Json::from(true)),
            ("width", Json::from(560)),
            ("height", Json::from(560)),
            ("picture", Json::obj([("entity", Json::from("/subject")), ("form", Json::from("clay")), ("labels", Json::from("short"))])),
        ]));
        assert_one_source_ok(&j_face, "zoom=region face");
        tiles.push(Tile { label: "SEMANTIC ZOOM: REGION=FACE".into(), image: img_face });

        let (j_eyes, img_eyes) = eng.render_nodes(Json::obj([
            ("recipe", Json::from("recipes/portrait_bob_1024.json")),
            ("zoom", Json::from("micro")),
            ("region", Json::from("eyes")),
            ("show_skeleton", Json::from(true)),
            ("show_calipers", Json::from(true)),
            ("width", Json::from(560)),
            ("height", Json::from(560)),
            ("picture", Json::obj([("entity", Json::from("/subject")), ("form", Json::from("world")), ("labels", Json::from("short"))])),
        ]));
        assert_one_source_ok(&j_eyes, "zoom=micro eyes");
        tiles.push(Tile { label: "SEMANTIC ZOOM: MICRO=EYES".into(), image: img_eyes });

        // Spawn the synthetic multi-anomaly diagnostic fixture so Tile 4 proves a genuine
        // multi-tile `1+K` contact sheet returned inline by `sight_nodes(auto_closeups=4)`.
        eng.delete_if_exists("subject");
        spawn_model(&mut eng, "subject", "recipes/diag_auto_closeups.json", [0.0, 0.0, 0.0], 0.0, None);
        let (j_auto, img_auto) = eng.render_nodes(Json::obj([
            ("recipe", Json::from("recipes/diag_auto_closeups.json")),
            ("zoom", Json::from("macro")),
            ("show_skeleton", Json::from(true)),
            ("show_calipers", Json::from(true)),
            ("width", Json::from(560)),
            ("height", Json::from(560)),
            (
                "picture",
                Json::obj([
                    ("entity", Json::from("/subject")),
                    ("form", Json::from("world")),
                    ("labels", Json::from("short")),
                    ("auto_closeups", Json::from(4)),
                ]),
            ),
        ]));
        let sheet_tiles = j_auto
            .get("contact_sheet")
            .and_then(|cs| cs.get("tiles"))
            .and_then(Json::as_array)
            .map_or(0, <[Json]>::len);
        assert!(sheet_tiles >= 2, "auto_closeups=4 on diag_auto_closeups must pack >= 2 tiles; got {j_auto}");
        tiles.push(Tile { label: format!("NATIVE AUTO_CLOSEUPS=4 SHEET ({sheet_tiles} TILES)"), image: fit_image(&img_auto, 560, 560) });

        let (w, h) = save_contact_sheet(
            &out_dir.join("wave_a_05_semantic_zoom_and_auto_closeups.png"),
            "WAVE A 05: SEMANTIC MAP ZOOM (MACRO -> FACE -> EYES) & AUTO-CLOSEUPS SHEET",
            2,
            &tiles,
        )
        .expect("save wave_a_05");
        summary_sheets.push(Json::obj([("file", Json::from("wave_a_05_semantic_zoom_and_auto_closeups.png")), ("w", Json::from(w)), ("h", Json::from(h))]));
    }

    // Query `engine_info` AFTER all renders so frame counts and GPU mesh totals reflect the run.
    let info = eng.ok("engine_info", Json::obj::<&str>([]));
    let (val_errs, msgs) = eng.audit_validation();
    assert_eq!(val_errs, 0, "Wave A showcase hit Vulkan validation errors: {msgs:#?}");

    let summary = Json::obj([
        ("engine_info", info),
        ("vulkan_validation_errors", Json::from(val_errs as u64)),
        ("sheets", Json::Arr(summary_sheets)),
    ]);
    std::fs::write(out_dir.join("WAVE_A_SUMMARY.json"), summary.to_pretty()).expect("write WAVE_A_SUMMARY.json");
}
