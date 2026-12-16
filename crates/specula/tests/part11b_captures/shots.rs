//! Renders all 9 high-resolution real RTX 4090 Vulkan visual showcase contact sheets +
//! `SUMMARY.json` for M6 Part 11 + Part 11b cold `sight-skeptic` review and user presentation.

use crate::fixtures;
use crate::sheet::{fit_image, save_contact_sheet, Tile};
use crate::{RunningEngine, TempDir};
use specula_core::png;
use specula_core::Json;
use specula_model::Style;
use std::collections::BTreeMap;
use std::path::Path;

fn v3(p: [f64; 3]) -> Json {
    Json::arr([Json::from(p[0]), Json::from(p[1]), Json::from(p[2])])
}

fn frame_args(eye: [f64; 3], target: [f64; 3], fov: f64, w: u32, h: u32, form: Option<&str>) -> Json {
    let mut fields = vec![
        ("eye", v3(eye)),
        ("target", v3(target)),
        ("fov_y_deg", Json::from(fov)),
        ("width", Json::from(w)),
        ("height", Json::from(h)),
    ];
    if let Some(f) = form {
        fields.push(("form", Json::from(f)));
    }
    Json::obj(fields)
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

pub fn run_all_showcase_captures(out_dir: &Path) {
    let tmp = TempDir::new("showcase");
    let proj = tmp.path().join("proj");
    fixtures::write_file(
        &proj,
        "specula.project.json",
        r#"{"schema": "specula.project.v1", "name": "part11b_showcase", "assets": "assets"}"#,
    );
    fixtures::write_file(&proj, "assets/style.json", fixtures::SHOWCASE_STYLE_JSON);
    let style = Style::parse(fixtures::SHOWCASE_STYLE_JSON).expect("parse showcase style");

    // Write human base body recipes.
    fixtures::write_file(&proj, "assets/recipes/male_p50.json", &fixtures::human_recipe("male_p50", "male", false, true));
    fixtures::write_file(&proj, "assets/recipes/female_p50.json", &fixtures::human_recipe("female_p50", "female", false, true));
    fixtures::write_file(&proj, "assets/recipes/female_anime.json", &fixtures::human_recipe("female_anime", "female", true, true));
    fixtures::write_file(&proj, "assets/recipes/male_anime.json", &fixtures::human_recipe("male_anime", "male", true, false));

    // Write hairstyle recipes on realistic & anime heads with distinct authentic melanin/dye colors.
    let hair_specs: &[(&str, &str, &str, &str, &str)] = &[
        ("hair_short_crop", "female", "hair_brown", r#"{"op": "pilus", "style": "short_crop", "sex": "female", "dye": "chestnut", "lod": 0, "seed": 11}"#, ""),
        (
            "hair_bob",
            "female",
            "hair_auburn",
            r#"{"op": "pilus", "style": "bob", "sex": "female", "part": "center", "dye": "auburn", "lod": 0, "seed": 22}"#,
            r#",
    { "name": "brows", "material": "hair_brown", "shape": { "op": "pilus", "style": "brows", "sex": "female", "dye": "chestnut", "lod": 0, "seed": 23 } }"#,
        ),
        ("hair_long_layered", "female", "hair_blonde", r#"{"op": "pilus", "style": "long_layered", "sex": "female", "dye": "blonde", "length": 0.36, "lod": 0, "seed": 33}"#, ""),
        ("hair_ponytail", "female", "hair_brown", r#"{"op": "pilus", "style": "ponytail", "sex": "female", "dye": "chestnut", "length": 0.34, "lod": 0, "seed": 44}"#, ""),
        ("hair_curly_afro", "female", "hair_black", r#"{"op": "pilus", "style": "curly_afro", "sex": "female", "dye": "charcoal", "eumelanin": 8.0, "curl": "VIII", "lod": 0, "seed": 55}"#, ""),
        ("hair_anime_layered", "female", "hair_anime", r#"{"op": "pilus", "style": "anime_layered", "sex": "female", "morph": "anime", "dye": "sapphire", "lod": 0, "seed": 66}"#, ""),
        (
            "hair_male_beard",
            "male",
            "hair_brown",
            r#"{"op": "pilus", "style": "short_crop", "sex": "male", "dye": "chestnut", "lod": 0, "seed": 77}"#,
            r#",
    { "name": "beard", "material": "hair_brown", "shape": { "op": "pilus", "style": "full_beard", "sex": "male", "dye": "chestnut", "lod": 0, "seed": 78 } },
    { "name": "brows", "material": "hair_brown", "shape": { "op": "pilus", "style": "brows", "sex": "male", "dye": "chestnut", "lod": 0, "seed": 79 } },
    { "name": "lashes", "material": "hair_black", "shape": { "op": "pilus", "style": "lashes", "sex": "male", "dye": "charcoal", "eumelanin": 8.0, "lod": 0, "seed": 80 } }"#,
        ),
        ("hair_lod1", "female", "hair_blonde", r#"{"op": "pilus", "style": "long_layered", "sex": "female", "dye": "blonde", "length": 0.36, "lod": 1, "seed": 33}"#, ""),
        ("hair_lod2", "female", "hair_blonde", r#"{"op": "pilus", "style": "long_layered", "sex": "female", "dye": "blonde", "length": 0.36, "lod": 2, "seed": 33}"#, ""),
    ];
    for &(name, sex, hmat, shape, extra) in hair_specs {
        let rec = fixtures::haired_human_recipe(
            name,
            sex,
            hmat,
            shape,
            extra,
            name == "hair_bob",
            name == "hair_anime_layered",
        );
        fixtures::write_file(&proj, &format!("assets/recipes/{name}.json"), &rec);
    }

    // Write ponytail wind-solver fixture + walk anim for female_p50 + hero sprite_bake anim.
    fixtures::write_ponytail_wind_fixture(&proj);
    let walk_anims = |rig_name: &str| {
        format!(
            r#"{{
  "anims": 1,
  "rig": "{rig_name}",
  "clips": [
    {{ "name": "walk", "kind": "gait", "body": "auto", "style": "human_walk", "duration": 1.0, "stride": 1.28, "loop": "loop" }},
    {{ "name": "idle", "kind": "idle", "body": "auto", "duration": 2.0, "loop": "loop" }}
  ]
}}"#
        )
    };
    fixtures::write_file(&proj, "assets/anims/female_p50.json", &walk_anims("female_p50"));
    fixtures::write_file(&proj, "assets/anims/hair_bob.json", &walk_anims("hair_bob"));

    // Expand exemplaria creatures.
    let mut creature_meta: BTreeMap<String, (String, [[f32; 3]; 2])> = BTreeMap::new();
    for kind in ["grey_wolf", "lion", "horse", "bear", "eagle", "dragon", "tiger"] {
        let (rel, bounds) = fixtures::write_exemplaria_creature(&proj, kind, &style);
        creature_meta.insert(kind.to_owned(), (rel, bounds));
    }

    let Some(mut eng) = RunningEngine::start(tmp.path(), &proj) else {
        panic!("Vulkan GPU required for SPECULA_PART11B_CAPTURES");
    };
    eng.setup_studio_env();
    eng.spawn_studio_lights_and_floor();

    let mut sheets_meta = Vec::new();
    let mut node_checks = Vec::new();

    // =========================================================================
    // SHEET 01: Human Base Bodies (Lit & Clay — Male, Female, Anime)
    // =========================================================================
    {
        let mut tiles = Vec::new();
        type BodyShot<'a> = (&'a str, &'a str, [f64; 3], [f64; 3], Option<&'a str>);
        let shots: &[BodyShot<'_>] = &[
            ("MALE P50 FRONT (LIT)", "recipes/male_p50.json", [0.0, 0.92, 2.55], [0.0, 0.88, 0.0], None),
            ("MALE P50 3/4 (LIT)", "recipes/male_p50.json", [1.55, 1.00, 2.05], [0.0, 0.88, 0.0], None),
            ("FEMALE P50 FRONT (LIT)", "recipes/female_p50.json", [0.0, 0.86, 2.40], [0.0, 0.82, 0.0], None),
            ("FEMALE P50 3/4 (LIT)", "recipes/female_p50.json", [1.45, 0.94, 1.92], [0.0, 0.82, 0.0], None),
            ("FEMALE P50 PROFILE (CLAY)", "recipes/female_p50.json", [2.35, 0.86, 0.05], [0.0, 0.82, 0.0], Some("clay")),
            ("MALE P50 BACK (CLAY)", "recipes/male_p50.json", [0.0, 0.92, -2.55], [0.0, 0.88, 0.0], Some("clay")),
            ("FEMALE ANIME FRONT (LIT)", "recipes/female_anime.json", [0.0, 0.86, 2.45], [0.0, 0.83, 0.0], None),
            ("MALE ANIME 3/4 (LIT)", "recipes/male_anime.json", [1.50, 0.96, 2.00], [0.0, 0.88, 0.0], None),
        ];
        for &(lbl, rec, eye, tgt, form) in shots {
            eng.delete_if_exists("subject");
            spawn_model(&mut eng, "subject", rec, [0.0, 0.0, 0.0], 0.0, None);
            let (_, img) = eng.render_frame(frame_args(eye, tgt, 42.0, 480, 600, form));
            tiles.push(Tile { label: lbl.into(), image: img });
        }
        eng.delete_if_exists("subject");
        let (w, h) = save_contact_sheet(
            &out_dir.join("01_human_bodies_lit_and_clay.png"),
            "01 HUMAN BASE BODIES: REALISTIC MALE / FEMALE & ANIME MORPHS (LIT & CLAY)",
            4,
            &tiles,
        )
        .expect("save sheet 01");
        sheets_meta.push(Json::obj([("file", Json::from("01_human_bodies_lit_and_clay.png")), ("w", Json::from(w)), ("h", Json::from(h))]));
    }

    // =========================================================================
    // SHEET 02: Visible Nodes, Skeleton & ANSUR II Calipers (Rest, Anime & Posed!)
    // =========================================================================
    {
        let mut tiles = Vec::new();
        type NodeSpec<'a> = (&'a str, &'a str, [f64; 3], [f64; 3], Option<Json>);
        let specs: &[NodeSpec<'_>] = &[
            ("MALE P50: NODES+SKEL+CALIPERS", "recipes/male_p50.json", [0.0, 0.92, 2.60], [0.0, 0.88, 0.0], None),
            ("FEMALE P50: NODES+SKEL+CALIPERS", "recipes/female_p50.json", [0.0, 0.86, 2.45], [0.0, 0.82, 0.0], None),
            ("FEMALE ANIME: MORPH LOCKSTEP", "recipes/female_anime.json", [0.0, 0.88, 2.50], [0.0, 0.84, 0.0], None),
            ("MALE P50 3/4: BONE CENTERING", "recipes/male_p50.json", [1.55, 0.98, 2.08], [0.0, 0.88, 0.0], None),
            ("FEMALE P50 PROFILE: SPINE+HEAD", "recipes/female_p50.json", [2.42, 0.86, 0.02], [0.0, 0.82, 0.0], None),
            (
                "FEMALE POSED: ARMS+HEAD LOCKSTEP",
                "recipes/female_p50.json",
                [0.42, 0.92, 2.98],
                [0.0, 0.86, 0.0],
                Some(Json::obj([
                    ("upperarm_l", Json::obj([("rot", v3([0.0, 0.0, -45.0]))])),
                    ("forearm_l", Json::obj([("rot", v3([-35.0, 0.0, 0.0]))])),
                    ("upperarm_r", Json::obj([("rot", v3([-30.0, 0.0, 35.0]))])),
                    ("head", Json::obj([("rot", v3([-8.0, 18.0, 0.0]))])),
                ])),
            ),
        ];
        eng.ok(
            "anim_set",
            Json::obj([
                ("recipe", Json::from("recipes/female_p50.json")),
                ("name", Json::from("raised_arms")),
                (
                    "clip",
                    Json::obj([
                        ("kind", Json::from("pose")),
                        ("duration", Json::from(1.0)),
                        (
                            "pose",
                            Json::obj([
                                ("upperarm_l", Json::obj([("rot", v3([0.0, 0.0, 42.0]))])),
                                ("forearm_l", Json::obj([("rot", v3([-38.0, 0.0, 0.0]))])),
                                ("upperarm_r", Json::obj([("rot", v3([-22.0, 0.0, -36.0]))])),
                                ("head", Json::obj([("rot", v3([-10.0, 26.0, 0.0]))])),
                            ]),
                        ),
                    ]),
                ),
            ]),
        );
        for &(lbl, rec, eye, tgt, ref pose) in specs {
            eng.delete_if_exists("subject");
            let anim = pose.as_ref().map(|_| {
                Json::obj([("clip", Json::from("raised_arms")), ("speed", Json::from(0.0))])
            });
            spawn_model(&mut eng, "subject", rec, [0.0, 0.0, 0.0], 0.0, anim);
            let mut fields = vec![
                ("recipe", Json::from(rec)),
                ("eye", v3(eye)),
                ("target", v3(tgt)),
                ("fov_y_deg", Json::from(42.0)),
                ("width", Json::from(520)),
                ("height", Json::from(640)),
                ("kinds", Json::arr([Json::from("joint"), Json::from("station")])),
                ("max_nodes", Json::from(256)),
                ("max_links", Json::from(512)),
                ("show_skeleton", Json::from(true)),
                ("show_calipers", Json::from(true)),
                (
                    "picture",
                    Json::obj([
                        ("entity", Json::from("/subject")),
                        ("form", Json::from("clay")),
                        ("labels", Json::from("short")),
                    ]),
                ),
            ];
            if pose.is_some() {
                fields.push(("live_pose", Json::from(true)));
            }
            let (j, img) = eng.render_nodes(Json::obj(fields));
            crate::assert_one_source_ok(&j, lbl);
            node_checks.push(Json::obj([("shot", Json::from(lbl)), ("one_source_ok", Json::from(true))]));
            tiles.push(Tile { label: lbl.into(), image: img });
        }
        eng.delete_if_exists("subject");
        let (w, h) = save_contact_sheet(
            &out_dir.join("02_human_bodies_nodes_skeleton_calipers.png"),
            "02 VISIBLE SKELETON, ANATOMICAL NODES & ANSUR II CALIPERS (SIGHT_NODES)",
            3,
            &tiles,
        )
        .expect("save sheet 02");
        sheets_meta.push(Json::obj([("file", Json::from("02_human_bodies_nodes_skeleton_calipers.png")), ("w", Json::from(w)), ("h", Json::from(h))]));
    }

    // =========================================================================
    // SHEET 03: Human Faces, 41-Bone Face Nodes/Calipers, Sculpted Ear & Opposed-Thumb Hand
    // =========================================================================
    {
        let mut tiles = Vec::new();
        // 1. Female face close-up (telephoto 24 deg at 0.72 m >= 0.25 m).
        eng.delete_if_exists("subject");
        spawn_model(&mut eng, "subject", "recipes/female_p50.json", [0.0, 0.0, 0.0], 0.0, None);
        let (_, f_face) = eng.render_frame(frame_args([0.08, 1.54, 0.72], [0.0, 1.52, 0.04], 24.0, 520, 520, None));
        tiles.push(Tile { label: "FEMALE P50 FACE (LIT+SKIN)".into(), image: f_face });

        // 2. Male face close-up.
        eng.delete_if_exists("subject");
        spawn_model(&mut eng, "subject", "recipes/male_p50.json", [0.0, 0.0, 0.0], 0.0, None);
        let (_, m_face) = eng.render_frame(frame_args([-0.10, 1.65, 0.75], [0.0, 1.63, 0.04], 24.0, 520, 520, None));
        tiles.push(Tile { label: "MALE P50 FACE (LIT+SKIN)".into(), image: m_face });

        // 3. Female Anime face close-up.
        eng.delete_if_exists("subject");
        spawn_model(&mut eng, "subject", "recipes/female_anime.json", [0.0, 0.0, 0.0], 0.0, None);
        let (_, a_face) = eng.render_frame(frame_args([0.08, 1.56, 0.80], [0.0, 1.54, 0.04], 25.0, 520, 520, None));
        tiles.push(Tile { label: "FEMALE ANIME FACE (LIT)".into(), image: a_face });

        // 4. Female 41-Bone Face Rig + 54 Landmarks + B1 Calipers (`sight_nodes`).
        eng.delete_if_exists("subject");
        spawn_model(&mut eng, "subject", "recipes/female_p50.json", [0.0, 0.0, 0.0], 0.0, None);
        let (fn_j, f_nodes) = eng.render_nodes(Json::obj([
            ("recipe", Json::from("recipes/female_p50.json")),
            ("eye", v3([0.0, 1.54, 0.74])),
            ("target", v3([0.0, 1.52, 0.04])),
            ("fov_y_deg", Json::from(25.0)),
            ("width", Json::from(520)),
            ("height", Json::from(520)),
            ("max_nodes", Json::from(256)),
            ("max_links", Json::from(512)),
            ("show_skeleton", Json::from(true)),
            ("show_calipers", Json::from(true)),
            (
                "picture",
                Json::obj([
                    ("entity", Json::from("/subject")),
                    ("form", Json::from("clay")),
                    ("labels", Json::from("short")),
                ]),
            ),
        ]));
        crate::assert_one_source_ok(&fn_j, "face 41-bone sight_nodes");
        node_checks.push(Json::obj([("shot", Json::from("FACE 41-BONE NODES+B1 CALIPERS")), ("one_source_ok", Json::from(true))]));
        tiles.push(Tile { label: "FACE 41-BONE NODES+B1 CALIPERS".into(), image: f_nodes });

        // 5. Sculpted Ear close-up (exact ear landmark from female median HeadLandmarks; side-3/4 view).
        let f_body = specula_corpus::Body::new(specula_corpus::Sex::Female, 1.628, 67.8).expect("female");
        let f_man = specula_model::homo::Homo::new(&f_body, &specula_model::homo::SHAPING);
        let f_lm = specula_model::homo::caput::HeadLandmarks::of_default(&f_man).expect("female lm");
        let ear_c = f_lm.pt("head.ear_l.front").unwrap_or([0.072, 1.49, -0.01]);
        let ear_tgt = [ear_c[0], ear_c[1], ear_c[2] - 0.014];
        let ear_eye = [ear_tgt[0] + 0.36, ear_tgt[1] + 0.02, ear_tgt[2] + 0.10];
        let (_, ear_img) = eng.render_frame(frame_args(ear_eye, ear_tgt, 20.0, 520, 520, None));
        tiles.push(Tile { label: "SCULPTED EAR DETAIL (SIDE 3/4)".into(), image: ear_img });

        // 6. Relaxed Opposed-Thumb Hand close-up (framed wide enough to keep all 5 fingertips inside!).
        let f_rig = specula_model::homo::forma::rig_styled(&f_man, &specula_model::homo::forma::BodyStyleOverrides::default(), true).expect("female rig");
        let hand_b = f_rig.bones.iter().find(|b| b.name == "hand_l").expect("hand_l");
        let hand_mid = [
            0.5 * f64::from(hand_b.head[0] + hand_b.tail[0]),
            0.5 * f64::from(hand_b.head[1] + hand_b.tail[1]),
            0.5 * f64::from(hand_b.head[2] + hand_b.tail[2]),
        ];
        let hand_tgt = [hand_mid[0] + 0.02, hand_mid[1] - 0.04, hand_mid[2]];
        let hand_eye = [hand_mid[0] + 0.28, hand_mid[1] + 0.04, hand_mid[2] + 0.58];
        let (_, hand_img) = eng.render_frame(frame_args(hand_eye, hand_tgt, 26.0, 520, 520, None));
        tiles.push(Tile { label: "OPPOSED-THUMB HAND (LIT)".into(), image: hand_img });
        eng.delete_if_exists("subject");

        let (w, h) = save_contact_sheet(
            &out_dir.join("03_human_faces_ears_hands_closeup.png"),
            "03 CLOSE-UP FACES, 41-BONE FACE NODES/CALIPERS, SCULPTED EAR & HAND",
            3,
            &tiles,
        )
        .expect("save sheet 03");
        sheets_meta.push(Json::obj([("file", Json::from("03_human_faces_ears_hands_closeup.png")), ("w", Json::from(w)), ("h", Json::from(h))]));
    }

    // =========================================================================
    // SHEET 04: Landmark-Anchored Parametric Hair & Anisotropic .spesh Hair Shader
    // =========================================================================
    {
        let mut tiles = Vec::new();
        let hshots: &[(&str, &str, [f64; 3], [f64; 3])] = &[
            ("SHORT CROP (BROWN)", "recipes/hair_short_crop.json", [0.34, 1.58, 0.78], [0.0, 1.52, 0.0]),
            ("BOB (AUBURN)", "recipes/hair_bob.json", [0.34, 1.58, 0.78], [0.0, 1.50, 0.0]),
            ("LONG LAYERED (BLONDE)", "recipes/hair_long_layered.json", [0.38, 1.52, 0.90], [0.0, 1.44, 0.0]),
            ("PONYTAIL (3/4 SIDE)", "recipes/hair_ponytail.json", [0.76, 1.54, -0.32], [0.0, 1.48, -0.06]),
            ("CURLY AFRO VIII (BLACK)", "recipes/hair_curly_afro.json", [0.36, 1.58, 0.84], [0.0, 1.54, 0.0]),
            ("ANIME LAYERED (CEL HALO)", "recipes/hair_anime_layered.json", [0.34, 1.56, 0.84], [0.0, 1.50, 0.0]),
            ("MALE BEARD+BROWS+LASHES", "recipes/hair_male_beard.json", [0.28, 1.66, 0.76], [0.0, 1.63, 0.03]),
        ];
        for &(lbl, rec, eye, tgt) in hshots {
            eng.delete_if_exists("subject");
            spawn_model(&mut eng, "subject", rec, [0.0, 0.0, 0.0], 0.0, None);
            let (_, img) = eng.render_frame(frame_args(eye, tgt, 30.0, 480, 520, None));
            tiles.push(Tile { label: lbl.into(), image: img });
        }
        // Tile 8: LOD0 / LOD1 / LOD2 side by side in one frame (all three heads & torsos cleanly inside frame).
        eng.delete_if_exists("subject");
        spawn_model(&mut eng, "lod0", "recipes/hair_long_layered.json", [-0.76, 0.0, 0.0], 12.0, None);
        spawn_model(&mut eng, "lod1", "recipes/hair_lod1.json", [0.0, 0.0, 0.0], 12.0, None);
        spawn_model(&mut eng, "lod2", "recipes/hair_lod2.json", [0.76, 0.0, 0.0], 12.0, None);
        let (_, lod_img) = eng.render_frame(frame_args([0.0, 1.32, 4.35], [0.0, 1.24, 0.0], 36.0, 480, 520, None));
        tiles.push(Tile { label: "LONG HAIR: LOD0 | LOD1 | LOD2".into(), image: lod_img });
        for n in ["lod0", "lod1", "lod2"] {
            eng.delete_if_exists(n);
        }

        let (w, h) = save_contact_sheet(
            &out_dir.join("04_hairstyles_and_hair_shader.png"),
            "04 PILUS HAIRSTYLES, FACIAL HAIR & ANISOTROPIC .SPESH HAIR SHADER",
            4,
            &tiles,
        )
        .expect("save sheet 04");
        sheets_meta.push(Json::obj([("file", Json::from("04_hairstyles_and_hair_shader.png")), ("w", Json::from(w)), ("h", Json::from(h))]));
    }

    // =========================================================================
    // SHEET 05: SecondaryChainSolver Wind-Blown Hair & 2D sprite_bake Atlas
    // =========================================================================
    {
        let mut tiles = Vec::new();
        for &(lbl, t_off) in &[
            ("PONYTAIL: CALM (T=0.00S)", 0.0),
            ("PONYTAIL: WIND GUST (T=0.65S)", 0.65),
            ("PONYTAIL: GUST+TURN (T=1.35S)", 1.35),
        ] {
            eng.delete_if_exists("wind_hero");
            spawn_model(
                &mut eng,
                "wind_hero",
                "recipes/hero_ponytail_wind.json",
                [0.0, 0.0, 0.0],
                0.0,
                Some(Json::obj([
                    ("clip", Json::from("wind_gust")),
                    ("speed", Json::from(0.0)),
                    ("time_offset", Json::from(t_off)),
                ])),
            );
            let (_, img) = eng.render_frame(frame_args([0.85, 1.56, -0.45], [0.05, 1.44, -0.08], 32.0, 512, 480, None));
            tiles.push(Tile { label: lbl.into(), image: img });
        }
        eng.delete_if_exists("wind_hero");

        // Real 2D `sprite_bake` isometric sprite sheet of a hair-wearing hero (`hair_bob`).
        let bake_j = eng.ok(
            "sprite_bake",
            Json::obj([
                ("recipe", Json::from("recipes/hair_bob.json")),
                ("clips", Json::arr([Json::from("walk")])),
                ("directions", Json::from(4)),
                ("frames", Json::from(4)),
                ("cell", Json::from(128)),
                ("view", Json::from("three_quarter")),
                ("light", Json::from("neutral")),
                ("path", Json::from("assets/sprites/hero_bob_iso.png")),
                ("wait_s", Json::from(20)),
            ]),
        );
        let atlas_path = proj.join("assets/sprites/hero_bob_iso.png");
        let atlas_bytes = std::fs::read(&atlas_path)
            .unwrap_or_else(|e| panic!("read sprite_bake atlas {}: {e} (resp={bake_j})", atlas_path.display()));
        let atlas_img = png::decode(&atlas_bytes).expect("decode sprite_bake PNG");
        // Show full atlas + two zoomed views in bottom row so every sprite detail is legible.
        let fitted = fit_image(&atlas_img, 512, 480);
        tiles.push(Tile { label: "2D SPRITE_BAKE: 4-DIR 3/4 ATLAS".into(), image: fitted });
        // Crop row 0 (front-facing 4-frame walk) and row 1 (side 4-frame walk) for crisp inspection.
        let half_h = (atlas_img.height / 2).max(1);
        let crop = |y0: u32, h: u32| -> png::Image {
            let mut buf = Vec::with_capacity((atlas_img.width * h * 4) as usize);
            for y in y0..(y0 + h).min(atlas_img.height) {
                let row0 = (y * atlas_img.width * 4) as usize;
                let row1 = row0 + (atlas_img.width * 4) as usize;
                buf.extend_from_slice(&atlas_img.rgba[row0..row1]);
            }
            fit_image(&png::Image { width: atlas_img.width, height: h.min(atlas_img.height - y0), rgba: buf }, 512, 480)
        };
        tiles.push(Tile { label: "SPRITE_BAKE: DIR 0-1 STRIP".into(), image: crop(0, half_h) });
        tiles.push(Tile { label: "SPRITE_BAKE: DIR 2-3 STRIP".into(), image: crop(half_h, atlas_img.height - half_h) });

        let (w, h) = save_contact_sheet(
            &out_dir.join("05_hair_wind_and_2d_sprite_bake.png"),
            "05 SECONDARY HAIR PHYSICS (WIND + HEAD TURN) & 2D SPRITE_BAKE HERO",
            3,
            &tiles,
        )
        .expect("save sheet 05");
        sheets_meta.push(Json::obj([("file", Json::from("05_hair_wind_and_2d_sprite_bake.png")), ("w", Json::from(w)), ("h", Json::from(h))]));
    }

    // =========================================================================
    // SHEET 06: Creature Silhouettes & Visible Skeleton/Node/Caliper Views
    // =========================================================================
    {
        let mut tiles = Vec::new();
        let c_list = [
            ("GREY WOLF (LIT)", "grey_wolf"),
            ("LION + PILUS MANE (LIT)", "lion"),
            ("HORSE + CREST MANE (LIT)", "horse"),
            ("BEAR (LIT)", "bear"),
            ("EAGLE (LIT)", "eagle"),
            ("DRAGON (LIT)", "dragon"),
        ];
        for &(lbl, kind) in &c_list {
            let (rec, [bmin, bmax]) = &creature_meta[kind];
            let cx = 0.5 * f64::from(bmin[0] + bmax[0]);
            let cy = 0.5 * f64::from(bmin[1] + bmax[1]);
            let cz = 0.5 * f64::from(bmin[2] + bmax[2]);
            let span = f64::from(
                (bmax[0] - bmin[0]).max(bmax[1] - bmin[1]).max(bmax[2] - bmin[2]),
            )
            .max(0.6);
            let eye = [cx + span * 1.15, cy + span * 0.42, cz + span * 0.88];
            eng.delete_if_exists("creature");
            spawn_model(&mut eng, "creature", rec, [0.0, 0.0, 0.0], 0.0, None);
            let (_, img) = eng.render_frame(frame_args(eye, [cx, cy, cz], 38.0, 512, 480, None));
            tiles.push(Tile { label: lbl.into(), image: img });
        }
        // Plus real `sight_nodes` visible skeleton + joints + calipers for grey_wolf and lion!
        for &(lbl, kind) in &[("WOLF: SKEL+JOINTS+CALIPERS", "grey_wolf"), ("LION: SKEL+JOINTS+CALIPERS", "lion")] {
            let (rec, [bmin, bmax]) = &creature_meta[kind];
            let cx = 0.5 * f64::from(bmin[0] + bmax[0]);
            let cy = 0.5 * f64::from(bmin[1] + bmax[1]);
            let cz = 0.5 * f64::from(bmin[2] + bmax[2]);
            let span = f64::from((bmax[0] - bmin[0]).max(bmax[1] - bmin[1]).max(bmax[2] - bmin[2])).max(0.6);
            let eye = [cx + span * 1.48, cy + span * 0.26, cz + span * 0.65];
            eng.delete_if_exists("creature");
            spawn_model(&mut eng, "creature", rec, [0.0, 0.0, 0.0], 0.0, None);
            let (j, img) = eng.render_nodes(Json::obj([
                ("recipe", Json::from(rec.as_str())),
                ("eye", v3(eye)),
                ("target", v3([cx, cy, cz])),
                ("fov_y_deg", Json::from(38.0)),
                ("width", Json::from(512)),
                ("height", Json::from(480)),
                ("kinds", Json::arr([Json::from("joint")])),
                ("max_nodes", Json::from(256)),
                ("max_links", Json::from(512)),
                ("show_skeleton", Json::from(true)),
                ("show_calipers", Json::from(true)),
                (
                    "picture",
                    Json::obj([
                        ("entity", Json::from("/creature")),
                        ("form", Json::from("clay")),
                        ("labels", Json::from("short")),
                    ]),
                ),
            ]));
            crate::assert_one_source_ok(&j, lbl);
            node_checks.push(Json::obj([("shot", Json::from(lbl)), ("one_source_ok", Json::from(true))]));
            tiles.push(Tile { label: lbl.into(), image: img });
        }
        eng.delete_if_exists("creature");

        let (w, h) = save_contact_sheet(
            &out_dir.join("06_creatures_silhouettes_and_nodes.png"),
            "06 CREATURE SILHOUETTES, PILUS MANES & VISIBLE SKELETON/CALIPERS",
            4,
            &tiles,
        )
        .expect("save sheet 06");
        sheets_meta.push(Json::obj([("file", Json::from("06_creatures_silhouettes_and_nodes.png")), ("w", Json::from(w)), ("h", Json::from(h))]));
    }

    // =========================================================================
    // SHEET 07: Separated Creature Jaws (+35 deg Open) & Closed Oral Pockets
    // =========================================================================
    {
        let mut tiles = Vec::new();
        let jaw_species: &[(&str, &str)] = &[
            ("GREY WOLF", "grey_wolf"),
            ("LION", "lion"),
            ("BEAR", "bear"),
            ("DRAGON", "dragon"),
        ];
        // Precompute head target & eye distance (>= 0.35 m from snout surface) per species.
        let head_cam = |kind: &str| -> ([f64; 3], [f64; 3]) {
            let (_, [bmin, bmax]) = &creature_meta[kind];
            let span = f64::from((bmax[2] - bmin[2]).max(bmax[1] - bmin[1])).max(0.8);
            let ty = f64::from(bmin[1] + (bmax[1] - bmin[1]) * if kind == "dragon" { 0.66 } else { 0.72 });
            let tz = f64::from(bmax[2] - (bmax[2] - bmin[2]) * 0.14);
            let dist = (span * if kind == "bear" { 0.62 } else { 0.52 }).max(0.58);
            ([dist * 0.78, ty + dist * 0.14, tz + dist * 0.82], [0.0, ty - 0.02 * span, tz])
        };

        // Row 1: Rest closed jaw close-ups.
        for &(title, kind) in jaw_species {
            let (rec, _) = &creature_meta[kind];
            let (eye, tgt) = head_cam(kind);
            eng.delete_if_exists("creature");
            spawn_model(&mut eng, "creature", rec, [0.0, 0.0, 0.0], 0.0, None);
            let (_, img) = eng.render_frame(frame_args(eye, tgt, 28.0, 512, 480, None));
            tiles.push(Tile { label: format!("{title}: REST CLOSED"), image: img });
        }
        // Row 2: Open jaw +35 deg via `anim_set` pose clip.
        for &(title, kind) in jaw_species {
            let (rec, _) = &creature_meta[kind];
            let (eye, tgt) = head_cam(kind);
            eng.ok(
                "anim_set",
                Json::obj([
                    ("recipe", Json::from(rec.as_str())),
                    ("name", Json::from("jaw_open_35")),
                    (
                        "clip",
                        Json::obj([
                            ("kind", Json::from("pose")),
                            ("duration", Json::from(1.0)),
                            ("pose", Json::obj([("jaw", Json::obj([("rot", v3([35.0, 0.0, 0.0]))]))])),
                        ]),
                    ),
                ]),
            );
            eng.delete_if_exists("creature");
            spawn_model(
                &mut eng,
                "creature",
                rec,
                [0.0, 0.0, 0.0],
                0.0,
                Some(Json::obj([("clip", Json::from("jaw_open_35")), ("speed", Json::from(0.0))])),
            );
            let (_, img) = eng.render_frame(frame_args(eye, tgt, 28.0, 512, 480, None));
            tiles.push(Tile { label: format!("{title}: JAW OPEN +35 DEG"), image: img });
        }
        eng.delete_if_exists("creature");

        let (w, h) = save_contact_sheet(
            &out_dir.join("07_creature_open_jaws_35deg_closeup.png"),
            "07 CREATURE SEPARATED JAWS & ORAL POCKETS: REST VS +35 DEG OPEN",
            4,
            &tiles,
        )
        .expect("save sheet 07");
        sheets_meta.push(Json::obj([("file", Json::from("07_creature_open_jaws_35deg_closeup.png")), ("w", Json::from(w)), ("h", Json::from(h))]));
    }

    // =========================================================================
    // SHEET 08: 41-Bone Expressions, Duchenne vs Polite & Deceptive Micro-Expression Leak
    // =========================================================================
    {
        let mut tiles = Vec::new();
        eng.delete_if_exists("actor");
        spawn_model(&mut eng, "actor", "recipes/hair_bob.json", [0.0, 0.0, 0.0], 0.0, None);
        let face_eye = [0.06, 1.54, 0.70];
        let face_tgt = [0.0, 1.52, 0.04];

        // Compute exact deceptive mask vs leaked <0.50 s micro-expression timestamps!
        let (t_mask, t_leak, peak_au4) = fixtures::find_deception_timestamps(7);
        eng.ok(
            "anim_set",
            Json::obj([
                ("recipe", Json::from("recipes/hair_bob.json")),
                ("name", Json::from("deceptive_smile")),
                (
                    "clip",
                    Json::obj([
                        ("kind", Json::from("expression")),
                        ("duration", Json::from(3.2)),
                        ("preset", Json::from("happy")),
                        ("veracity", Json::from("deceptive")),
                        ("concealed_emotion", Json::from("angry")),
                        ("tell_intensity", Json::from(0.95)),
                        ("expressiveness", Json::from(1.15)),
                        ("seed", Json::from(7)),
                        ("onset", Json::from(0.05)),
                        ("release", Json::from(0.05)),
                    ]),
                ),
            ]),
        );

        let expr_tiles: &[(&str, Option<Json>, Option<f64>)] = &[
            ("NEUTRAL (REST)", None, None),
            ("HAPPY (DUCHENNE AU6+12)", Some(Json::obj([("preset", Json::from("happy")), ("intensity", Json::from(1.15))])), None),
            ("POLITE SMILE (AU12 ONLY)", Some(Json::obj([("preset", Json::from("polite_smile")), ("intensity", Json::from(1.15))])), None),
            ("DECEPTIVE: MASKED SMILE", None, Some(t_mask)),
            ("DECEPTIVE: <0.5S LEAK PEAK", None, Some(t_leak)),
            ("SKEPTICAL (ASYM BROW)", Some(Json::obj([("preset", Json::from("skeptical")), ("intensity", Json::from(1.2))])), None),
            ("CONTEMPT (UNILAT AU14)", Some(Json::obj([("preset", Json::from("contempt")), ("intensity", Json::from(1.25))])), None),
            ("ANGRY (AU4+7+23)", Some(Json::obj([("preset", Json::from("angry")), ("intensity", Json::from(1.2))])), None),
            ("DISGUST (AU9+10)", Some(Json::obj([("preset", Json::from("disgust")), ("intensity", Json::from(1.2))])), None),
            ("FEAR (AU1+2+4+5+20+26)", Some(Json::obj([("preset", Json::from("fear")), ("intensity", Json::from(1.2))])), None),
            ("SAD (AU1+4+15)", Some(Json::obj([("preset", Json::from("sad")), ("intensity", Json::from(1.2))])), None),
            ("SURPRISED (AU1+2+5+26)", Some(Json::obj([("preset", Json::from("surprised")), ("intensity", Json::from(1.2))])), None),
        ];

        for (lbl, expr_opt, clip_t) in expr_tiles {
            eng.delete_if_exists("actor");
            if let Some(t_off) = clip_t {
                spawn_model(
                    &mut eng,
                    "actor",
                    "recipes/hair_bob.json",
                    [0.0, 0.0, 0.0],
                    0.0,
                    Some(Json::obj([
                        ("clip", Json::from("deceptive_smile")),
                        ("speed", Json::from(0.0)),
                        ("time_offset", Json::from(*t_off)),
                    ])),
                );
            } else {
                spawn_model(&mut eng, "actor", "recipes/hair_bob.json", [0.0, 0.0, 0.0], 0.0, None);
                if let Some(e) = expr_opt {
                    let mut fields: Vec<(String, Json)> = e.as_object().map(<[_]>::to_vec).unwrap_or_default();
                    fields.push(("entity".into(), Json::from("actor")));
                    fields.push(("blend_s".into(), Json::from(0.0)));
                    fields.push(("micro_life".into(), Json::from(false)));
                    eng.ok("anim_expression", Json::Obj(fields));
                }
            }
            let (_, img) = eng.render_frame(frame_args(face_eye, face_tgt, 23.0, 440, 440, None));
            tiles.push(Tile { label: (*lbl).to_owned(), image: img });
        }
        eng.delete_if_exists("actor");

        let (w, h) = save_contact_sheet(
            &out_dir.join("08_expressions_truth_deception_sheet.png"),
            &format!("08 41-BONE EXPRESSIONS, DUCHENNE VS POLITE & DECEPTIVE LEAK (AU4={peak_au4:.2})"),
            4,
            &tiles,
        )
        .expect("save sheet 08");
        sheets_meta.push(Json::obj([("file", Json::from("08_expressions_truth_deception_sheet.png")), ("w", Json::from(w)), ("h", Json::from(h))]));
    }

    // =========================================================================
    // SHEET 09: Temperament Expressiveness Spectrum & Hip-Clear Biped Walk
    // =========================================================================
    {
        let mut tiles = Vec::new();
        // Row 1: Same emotional event (`surprised` + slight `angry` blend) across 4 temperaments.
        eng.delete_if_exists("actor");
        spawn_model(&mut eng, "actor", "recipes/hair_bob.json", [0.0, 0.0, 0.0], 0.0, None);
        for &(lbl, temp, expr_scale) in &[
            ("STOIC (EXPR=0.30)", "stoic", 0.30),
            ("RESERVED (EXPR=0.60)", "reserved", 0.60),
            ("NATURAL (EXPR=1.00)", "natural", 1.00),
            ("ANIMATED (EXPR=1.35)", "animated", 1.35),
        ] {
            eng.ok(
                "anim_expression",
                Json::obj([
                    ("entity", Json::from("actor")),
                    ("preset", Json::from("surprised")),
                    ("temperament", Json::from(temp)),
                    ("expressiveness", Json::from(expr_scale)),
                    ("intensity", Json::from(1.1)),
                    ("blend_s", Json::from(0.0)),
                    ("micro_life", Json::from(false)),
                ]),
            );
            let (_, img) = eng.render_frame(frame_args([0.06, 1.54, 0.72], [0.0, 1.52, 0.04], 23.0, 460, 480, None));
            tiles.push(Tile { label: lbl.into(), image: img });
        }
        eng.delete_if_exists("actor");

        // Row 2: Natural hip-clear biped walk cycle (4 phases, front 3/4).
        for &(lbl, phase) in &[
            ("WALK 0% (ARM CLEARANCE)", 0.00),
            ("WALK 25% (MID-SWING)", 0.25),
            ("WALK 50% (OPPOSITE STRIDE)", 0.50),
            ("WALK 75% (PASSING PHASE)", 0.75),
        ] {
            eng.delete_if_exists("walker");
            spawn_model(
                &mut eng,
                "walker",
                "recipes/female_p50.json",
                [0.0, 0.0, 0.0],
                0.0,
                Some(Json::obj([
                    ("clip", Json::from("walk")),
                    ("speed", Json::from(0.0)),
                    ("time_offset", Json::from(phase)),
                ])),
            );
            let (_, img) = eng.render_frame(frame_args([0.48, 0.92, 2.72], [0.0, 0.82, 0.0], 42.0, 460, 480, None));
            tiles.push(Tile { label: lbl.into(), image: img });
        }
        eng.delete_if_exists("walker");

        let (w, h) = save_contact_sheet(
            &out_dir.join("09_temperament_spectrum_and_walk.png"),
            "09 EXPRESSIVENESS SPECTRUM (STOIC..ANIMATED) & HIP-CLEAR BIPED WALK",
            4,
            &tiles,
        )
        .expect("save sheet 09");
        sheets_meta.push(Json::obj([("file", Json::from("09_temperament_spectrum_and_walk.png")), ("w", Json::from(w)), ("h", Json::from(h))]));
    }

    let engine_info_post = eng.ok("engine_info", Json::obj::<&str>([]));
    let validation_enabled = engine_info_post.get("validation").and_then(Json::as_bool).unwrap_or(false);
    let sdk_layer_present = std::path::Path::new(r"C:\VulkanSDK\1.4.363.0\Bin\VkLayer_khronos_validation.json").is_file();
    if sdk_layer_present {
        assert!(
            validation_enabled,
            "Khronos validation layer JSON is readable on this machine, so engine_info.validation must be true"
        );
    }
    let perf = eng.ok("perf_frame", Json::obj::<&str>([]));
    let (val_errors, val_msgs, trace_incidents) = eng.audit_validation();
    assert_eq!(
        val_errors, 0,
        "expected 0 Vulkan validation errors during showcase capture, got: {val_msgs:?}"
    );

    let summary = Json::obj([
        ("engine_info", engine_info_post),
        ("intel_igpu_verified", Json::from(false)),
        ("vulkan_validation_enabled", Json::from(validation_enabled)),
        ("vulkan_validation_errors", Json::from(val_errors)),
        ("capture_validation_warnings", Json::arr(val_msgs.iter().map(|s| Json::from(s.as_str())))),
        ("trace_incidents", trace_incidents),
        ("perf_frame", perf),
        ("sheets", Json::arr(sheets_meta)),
        ("sight_nodes_checks", Json::arr(node_checks)),
        ("quantitative_anatomy", fixtures::quantitative_anatomy_summary()),
    ]);
    std::fs::write(out_dir.join("SUMMARY.json"), summary.to_pretty()).expect("write SUMMARY.json");
}
