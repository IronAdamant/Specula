//! Fixture recipes, style definition, exemplaria creature expansion, deterministic hair-wind
//! solver clips, and quantitative anatomy telemetry for M6 Part 11 / 11b captures.

use specula_anim::facial::{evaluate_params_at, Au, FacialParams, Veracity};
use specula_anim::math::Affine;
use specula_anim::secondary::{CapsuleCollider, SecondaryChainConfig, SecondaryChainSolver, WindField};
use specula_anim::Skeleton;
use specula_core::Json;
use specula_corpus::{Body, Sex};
use specula_exemplaria::{expand, library, Roles};
use specula_model::homo::caput::HeadLandmarks;
use specula_model::homo::forma::{self, BodyStyleOverrides};
use specula_model::homo::Homo;
use specula_model::nervus::inspect::inspect_homo_body;
use specula_model::nervus::planum_data::{self, BodyPlanData};
use specula_model::pilus::{self, HairAnchorSet, HairParams, HairStyle};
use specula_model::Style;
use std::path::Path;

/// Shared project style with micro-detail skin/fur/scales + anisotropic `Material::Hair` presets.
pub const SHOWCASE_STYLE_JSON: &str = r##"{
  "style": "part11b_showcase",
  "palette": {
    "skin_warm": "#d7a688",
    "skin_cool": "#d9b098",
    "skin_anime": "#f2cdb4",
    "sapphire": "#2c56b8",
    "chestnut": "#58351e",
    "auburn": "#8c3a1e",
    "blonde": "#e4be64",
    "charcoal": "#161515"
  },
  "materials": {
    "skin": { "color": "#d7a688", "roughness": 0.62, "specular": 0.25, "micro_detail": { "preset": "skin", "size": 32, "seed": 7 } },
    "skin_male": { "color": "#cca082", "roughness": 0.65, "specular": 0.22, "micro_detail": { "preset": "skin", "size": 32, "seed": 11 } },
    "skin_anime": { "color": "#f2cdb4", "roughness": 0.56, "specular": 0.20 },
    "hair_brown": { "color": "#58351e", "roughness": 0.42, "hair": { "sheen": 0.72, "anisotropy": 0.88 } },
    "hair_auburn": { "color": "#8c3a1e", "roughness": 0.40, "hair": { "sheen": 0.78, "anisotropy": 0.90 } },
    "hair_blonde": { "color": "#e4be64", "roughness": 0.36, "hair": { "sheen": 0.85, "anisotropy": 0.92 } },
    "hair_black": { "color": "#161515", "roughness": 0.44, "hair": { "sheen": 0.70, "anisotropy": 0.88 } },
    "hair_anime": { "color": "#2c56b8", "roughness": 0.30, "hair": { "preset": "anime", "sheen": 1.0, "anisotropy": 0.95, "stylised_band": 1.0 } },
    "coat": { "color": "#8a7866", "roughness": 0.82, "micro_detail": { "preset": "fur", "size": 32, "seed": 3 } },
    "mane": { "color": "#6a4828", "roughness": 0.64, "hair": { "preset": "fur", "sheen": 0.55, "anisotropy": 0.80, "medulla_scatter": 0.50 } },
    "horn": { "color": "#443d36", "roughness": 0.58 },
    "accent": { "color": "#b49e84", "roughness": 0.76 },
    "eye": { "color": "#28221e", "roughness": 0.16, "specular": 0.85 },
    "belly": { "color": "#baa890", "roughness": 0.78 },
    "plumage": { "color": "#5c4a38", "roughness": 0.74, "micro_detail": { "preset": "feathers", "size": 32, "seed": 5 } },
    "beak": { "color": "#c99a32", "roughness": 0.48 },
    "scales": { "color": "#3d5a46", "roughness": 0.52, "micro_detail": { "preset": "scales", "size": 32, "seed": 9 } },
    "membrane": { "color": "#563b36", "roughness": 0.68 },
    "claws": { "color": "#463424", "roughness": 0.68, "hair": { "preset": "fur", "sheen": 0.42, "anisotropy": 0.78, "medulla_scatter": 0.45 } },
    "teeth": { "color": "#e2dcc8", "roughness": 0.35 }
  },
  "roles": {
    "body": "coat",
    "fur": "coat",
    "pelt": "coat",
    "skin": "skin",
    "hide": "coat",
    "scale": "scales",
    "wing": "membrane",
    "wing_membrane": "membrane",
    "claw": "claws",
    "hoof": "horn",
    "talon": "claws",
    "feather": "plumage",
    "primary": "plumage",
    "trim": "accent",
    "crest": "mane",
    "tail": "mane"
  }
}"##;

pub fn write_file(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).expect("mkdir parent");
    std::fs::write(p, text).expect("write file");
}

pub fn human_recipe(name: &str, sex: &str, anime: bool, full_expr: bool) -> String {
    let mat = if anime {
        "skin_anime"
    } else if sex == "male" {
        "skin_male"
    } else {
        "skin"
    };
    let style_kv = if anime { r#", "style": "anime""# } else { "" };
    let expr_kv = if full_expr { r#", "expressions_full": true"# } else { "" };
    format!(
        r##"{{
  "recipe": 1,
  "name": "{name}",
  "lods": [],
  "rig": {{ "homo": {{ "sex": "{sex}"{style_kv}{expr_kv} }} }},
  "parts": [
    {{ "name": "body", "material": "{mat}", "shape": {{ "op": "homo_body", "sex": "{sex}", "subdiv": 1{style_kv}{expr_kv} }} }}
  ]
}}"##
    )
}

pub fn haired_human_recipe(
    name: &str,
    sex: &str,
    hair_mat: &str,
    hair_shape_json: &str,
    extra_parts: &str,
    full_expr: bool,
    anime: bool,
) -> String {
    let mat = if anime {
        "skin_anime"
    } else if sex == "male" {
        "skin_male"
    } else {
        "skin"
    };
    let style_kv = if anime { r#", "style": "anime""# } else { "" };
    let expr_kv = if full_expr { r#", "expressions_full": true"# } else { "" };
    format!(
        r##"{{
  "recipe": 1,
  "name": "{name}",
  "lods": [],
  "rig": {{ "homo": {{ "sex": "{sex}"{style_kv}{expr_kv} }} }},
  "parts": [
    {{ "name": "body", "material": "{mat}", "shape": {{ "op": "homo_body", "sex": "{sex}", "subdiv": 1{style_kv}{expr_kv} }} }},
    {{ "name": "hair", "material": "{hair_mat}", "shape": {hair_shape_json} }}{extra_parts}
  ]
}}"##
    )
}

/// Builds a female hero recipe whose rig includes the 19 `homo` bones PLUS `pilus`'s 3 ponytail
/// chain bones (`hair_ponytail_0..2`), plus a keyed `.anims.json` whose frames are solved directly
/// by `SecondaryChainSolver` under calm, strong gust, and gust + head turn.
pub fn write_ponytail_wind_fixture(proj: &Path) {
    let body = Body::new(Sex::Female, 1.628, 67.8).expect("female median body");
    let man = Homo::new(&body, &specula_model::homo::SHAPING);
    let lm = HeadLandmarks::of_default(&man).expect("female landmarks");
    let mut base_rig = forma::rig_styled(&man, &BodyStyleOverrides::default(), true).expect("female rig");
    let head_idx = base_rig.find("head").expect("head bone");

    let mut hp = HairParams::for_style(HairStyle::Ponytail);
    hp.length_m = 0.34;
    hp.seed = 42;
    let built_hair = pilus::build_hair(&hp, &HairAnchorSet::from_head_landmarks(&lm)).expect("ponytail");
    let base_len = base_rig.bones.len();
    let mut chain_indices = Vec::new();
    for (ci, cb) in built_hair.chain_bones.iter().enumerate() {
        let parent = match cb.parent {
            None => Some(head_idx),
            Some(p) => Some(base_len + p),
        };
        chain_indices.push(base_rig.bones.len());
        base_rig.bones.push(specula_model::Bone {
            name: cb.name.clone(),
            parent,
            head: cb.head,
            tail: cb.tail,
        });
        let _ = ci;
    }

    // Serialize explicit rig bones for the recipe.
    let mut bone_vals = Vec::with_capacity(base_rig.bones.len());
    for b in &base_rig.bones {
        let mut fields = vec![
            ("name", Json::from(b.name.as_str())),
            (
                "head",
                Json::arr(b.head.iter().map(|&v| Json::from(f64::from(v)))),
            ),
            (
                "tail",
                Json::arr(b.tail.iter().map(|&v| Json::from(f64::from(v)))),
            ),
        ];
        if let Some(pi) = b.parent {
            fields.push(("parent", Json::from(base_rig.bones[pi].name.as_str())));
        }
        bone_vals.push(Json::obj(fields));
    }

    let recipe = Json::obj([
        ("recipe", Json::from(1)),
        ("name", Json::from("hero_ponytail_wind")),
        ("lods", Json::arr(Vec::<Json>::new())),
        ("rig", Json::obj([("bones", Json::arr(bone_vals))])),
        (
            "parts",
            Json::arr([
                Json::obj([
                    ("name", Json::from("body")),
                    ("material", Json::from("skin")),
                    (
                        "shape",
                        Json::obj([
                            ("op", Json::from("homo_body")),
                            ("sex", Json::from("female")),
                            ("subdiv", Json::from(1)),
                        ]),
                    ),
                ]),
                Json::obj([
                    ("name", Json::from("hair")),
                    ("material", Json::from("hair_auburn")),
                    (
                        "shape",
                        Json::obj([
                            ("op", Json::from("pilus")),
                            ("style", Json::from("ponytail")),
                            ("sex", Json::from("female")),
                            ("eumelanin", Json::from(0.65)),
                            ("pheomelanin", Json::from(2.6)),
                            ("length", Json::from(0.34)),
                            ("lod", Json::from(0)),
                            ("seed", Json::from(42)),
                        ]),
                    ),
                ]),
            ]),
        ),
    ]);
    write_file(proj, "assets/recipes/hero_ponytail_wind.json", &recipe.to_pretty());

    // Solve deterministic SecondaryChainSolver trajectories over 90 fixed 60 Hz steps (1.5 s).
    let skel = Skeleton::from_rig(&base_rig).expect("skeleton from ponytail rig");
    let colliders = CapsuleCollider::human_default(&skel);
    let mut cfg = SecondaryChainConfig::dry_hair(chain_indices.clone());
    cfg.stiffness = 0.08;
    cfg.damping = 0.06;
    cfg.drag = 1.65;
    let mut solver = SecondaryChainSolver::new(&skel, vec![cfg], colliders).expect("secondary solver");

    let dt = 1.0_f32 / 60.0;
    let mut times: Vec<f64> = Vec::new();
    let mut head_quats: Vec<[f32; 4]> = Vec::new();
    let mut chain_quats: Vec<Vec<[f32; 4]>> = vec![Vec::new(); chain_indices.len()];

    for step in 0..=90 {
        let t = step as f32 * dt;
        let mut pose = skel.rest_pose();
        // Frame 0..12: calm. Frame 12..55: strong cross-wind gust. Frame 55..90: gust + head turn.
        let gust = ((t - 0.15) / 0.25).clamp(0.0, 1.0);
        let wind = WindField {
            base_ms: [22.0 * gust, 6.0 * gust, -14.0 * gust],
            gust_amp_ms: 6.0 * gust,
            gust_freq_hz: 1.6,
            spatial_freq: 0.7,
            seed: 42,
        };
        let yaw_deg = if t > 0.80 { ((t - 0.80) / 0.55).clamp(0.0, 1.0) * 32.0 } else { 0.0 };
        pose.local[head_idx].r = specula_anim::math::qeuler([0.0, yaw_deg, 0.0]);
        solver.step(&skel, &mut pose, Affine::IDENTITY, &wind, dt);

        if step % 3 == 0 {
            times.push((step as f64 / 60.0).min(1.5));
            head_quats.push(pose.local[head_idx].r);
            for (k, &bi) in chain_indices.iter().enumerate() {
                chain_quats[k].push(pose.local[bi].r);
            }
        }
    }

    let make_track = |bone: &str, qs: &[[f32; 4]]| {
        Json::obj([
            ("bone", Json::from(bone)),
            ("channel", Json::from("rotation")),
            ("interp", Json::from("linear")),
            ("times", Json::arr(times.iter().map(|&t| Json::from(t)))),
            (
                "values",
                Json::arr(qs.iter().map(|q| Json::arr(q.iter().map(|&v| Json::from(f64::from(v)))))),
            ),
        ])
    };
    let mut tracks = vec![make_track("head", &head_quats)];
    for (k, &bi) in chain_indices.iter().enumerate() {
        tracks.push(make_track(&base_rig.bones[bi].name, &chain_quats[k]));
    }
    let anims = Json::obj([
        ("anims", Json::from(1)),
        ("rig", Json::from("hero_ponytail_wind")),
        (
            "clips",
            Json::arr([Json::obj([
                ("name", Json::from("wind_gust")),
                ("kind", Json::from("clip")),
                ("duration", Json::from(1.5)),
                ("loop", Json::from("once")),
                ("tracks", Json::arr(tracks)),
            ])]),
        ),
    ]);
    let anims_text = anims.to_pretty();
    specula_anim::AnimSet::load(&anims_text, skel).expect("valid ponytail wind anims");
    write_file(proj, "assets/anims/hero_ponytail_wind.json", &anims_text);
}

struct StyleRoles<'a>(&'a Style);

impl Roles for StyleRoles<'_> {
    fn preset(&self, role: &str, hint: &str) -> Result<String, String> {
        // Prefer exact material name if present, else style role mapping, else nearest color match.
        if self.0.materials.contains_key(role) {
            return Ok(role.to_owned());
        }
        if let Ok(mapped) = self.0.role(role, Some(hint)) {
            return Ok(mapped.to_owned());
        }
        Ok("coat".to_owned())
    }
}

/// Expands an exemplaria creature kind (`grey_wolf`, `lion`, `horse`, `bear`, `eagle`, `dragon`,
/// `tiger`) into `assets/recipes/<name>.json` and `assets/anims/<name>.json`, returning its
/// resolved recipe path and world bounding box `[min, max]`.
pub fn write_exemplaria_creature(proj: &Path, kind_name: &str, style: &Style) -> (String, [[f32; 3]; 2]) {
    let entry = library::entry(kind_name).unwrap_or_else(|| panic!("unknown exemplaria kind {kind_name}"));
    let resolved = entry.resolved().unwrap_or_else(|e| panic!("resolve {kind_name}: {e}"));
    let exp = expand(&resolved, None, &StyleRoles(style), &entry.from())
        .unwrap_or_else(|e| panic!("expand {kind_name}: {e}"));
    let rel_recipe = format!("recipes/{kind_name}.json");
    write_file(proj, &format!("assets/{rel_recipe}"), &exp.recipe);
    if let Some(ref anims) = exp.anims {
        if !anims.is_empty() {
            write_file(proj, &format!("assets/anims/{kind_name}.json"), anims);
        }
    }
    let built = specula_model::build(&exp.recipe, &specula_model::BuildParams::new(style))
        .unwrap_or_else(|e| panic!("build {kind_name}: {e}"));
    let b = built.bounds;
    (rel_recipe, [b.min, b.max])
}

/// Finds exact timestamps `(t_mask, t_leak_peak)` in `[0, 3.2)` for a deceptive smile concealing
/// anger so Shot 8 captures both the calm masked smile and the `< 0.50 s` leaked micro-expression.
pub fn find_deception_timestamps(seed: u64) -> (f64, f64, f32) {
    let p = FacialParams {
        preset: "happy".into(),
        veracity: Veracity::Deceptive,
        concealed_emotion: Some("angry".into()),
        tell_intensity: 0.95,
        expressiveness: 1.15,
        seed,
        micro_life: false,
        ..FacialParams::default()
    };
    let mut best_leak_t = 0.5_f64;
    let mut best_au4 = -1.0_f32;
    let mut best_mask_t = 0.05_f64;
    let mut lowest_au4 = 99.0_f32;
    for i in 0..320 {
        let t = i as f64 * 0.01;
        let st = evaluate_params_at(&p, t, 0.0);
        let au4 = st.get_l(Au::Au4).max(st.get_r(Au::Au4));
        if au4 > best_au4 {
            best_au4 = au4;
            best_leak_t = t;
        }
        if au4 < lowest_au4 && st.get_l(Au::Au12) > 0.3 {
            lowest_au4 = au4;
            best_mask_t = t;
        }
    }
    (best_mask_t, best_leak_t, best_au4)
}

/// Computes direct quantitative anatomy & creature jaw telemetry for `SUMMARY.json`.
pub fn quantitative_anatomy_summary() -> Json {
    let mut human_rows = Vec::new();
    for (label, sex, stature, weight, anime) in [
        ("male_p50_41b", Sex::Male, 1.756, 85.5, false),
        ("female_p50_41b", Sex::Female, 1.628, 67.8, false),
        ("female_anime_41b", Sex::Female, 1.628, 67.8, true),
    ] {
        let body = Body::new(sex, stature, weight).expect("median body");
        let man = Homo::new(&body, &specula_model::homo::SHAPING);
        let style = if anime {
            BodyStyleOverrides::anime().with_expressions_full(true)
        } else {
            BodyStyleOverrides::default().with_expressions_full(true)
        };
        let built = forma::build_styled(&man, 1, &style).expect("build styled body");
        let rep = inspect_homo_body(&man, &built, None);
        let face = rep.face.as_ref().expect("face proportions");
        let bprop = rep.body.as_ref().expect("body proportions");
        let is_stylised = anime;
        human_rows.push(Json::obj([
            ("label", Json::from(label)),
            ("stylised_morph", Json::from(is_stylised)),
            ("pass", Json::from(if is_stylised { rep.skeleton.joints_inside_mesh == rep.skeleton.joints_checked && rep.skeleton.bad_weight_verts == 0 && rep.skeleton.max_sym_err_mm <= 0.15 } else { rep.pass })),
            ("bones_inside", Json::from(rep.skeleton.joints_inside_mesh)),
            ("bones_total", Json::from(rep.skeleton.joints_checked)),
            ("bad_weight_verts", Json::from(rep.skeleton.bad_weight_verts)),
            ("landmark_mean_mm", Json::from(face.mean_surface_err_mm)),
            ("landmark_max_mm", Json::from(face.max_surface_err_mm)),
            ("symmetry_max_mm", Json::from(rep.skeleton.max_sym_err_mm)),
            ("orbital_clearance_mm", Json::from(face.min_orbital_clearance_mm)),
            ("heads_in_stature", Json::from(bprop.heads_in_stature)),
            ("waist_to_hip_ratio", Json::from(bprop.waist_to_hip_ratio)),
            ("shoulder_to_hip_ratio", Json::from(bprop.shoulder_to_hip_ratio)),
            ("thumb_volar_tilt_deg", Json::from(bprop.thumb_volar_tilt_deg)),
            ("thumb_pronation_deg", Json::from(bprop.thumb_pronation_deg)),
            ("ansur_pass", Json::from(bprop.calipers.iter().filter(|c| c.pass).count())),
            ("ansur_total", Json::from(bprop.calipers.len())),
            ("b1_face_pass", Json::from(face.calipers.iter().filter(|c| c.pass).count())),
            ("b1_face_total", Json::from(face.calipers.len())),
        ]));
    }

    let style = Style::parse(SHOWCASE_STYLE_JSON).expect("parse showcase style");
    let mut creature_rows = Vec::new();
    for kind_name in ["grey_wolf", "lion", "horse", "bear", "eagle", "dragon"] {
        let Some(entry) = library::entry(kind_name) else { continue };
        let Ok(resolved) = entry.resolved() else { continue };
        let Ok(exp) = expand(&resolved, None, &StyleRoles(&style), &entry.from()) else { continue };
        let Ok(root) = Json::parse(&exp.recipe) else { continue };
        let Some(plan_json) = root
            .get("parts")
            .and_then(Json::as_array)
            .and_then(|parts| parts.iter().find_map(|p| p.get("shape").and_then(|s| s.get("plan"))))
        else {
            continue;
        };
        let Ok(data) = BodyPlanData::from_json(plan_json) else { continue };
        let Ok(built) = planum_data::build_body(&data, Some(0)) else { continue };
        let jaw_deg = data.mouth.as_ref().map(|_| 35.0);
        let ins = planum_data::plan_inspect_data(&data, &built, jaw_deg);
        let j = ins.to_json();
        creature_rows.push(Json::obj([
            ("species", Json::from(kind_name)),
            ("has_mouth", Json::from(data.mouth.is_some())),
            ("calipers", j.get("calipers").cloned().unwrap_or(Json::Null)),
            ("containment", j.get("containment").cloned().unwrap_or(Json::Null)),
            ("nodes_count", Json::from(ins.nodes.len())),
            ("skeleton_links_count", Json::from(ins.skeleton_links.len())),
        ]));
    }

    Json::obj([
        ("human_anatomy", Json::arr(human_rows)),
        ("creature_jaws_and_plans", Json::arr(creature_rows)),
    ])
}
