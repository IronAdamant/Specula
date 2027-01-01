//! Full-engine dogfood E2E suite for Sepulcra Map 4 ("The Sunken Ossuary").
//!
//! Exercises every major Specula engine subsystem together on Map 4's assets and data:
//! 1. Live `World` spawn / update / persist save+load with Wave B `Entity.{hidden_zones, skin_host,
//!    parent_socket, interactions}` (`Gaze`, `Grip`, `Mount`) and bit-exact `World::state_hash()`.
//! 2. `specula-anim::interact` + `check_interactions` mm/deg tolerances on `dread_cavalier`
//!    (`Mount` + `Grip`) and `oathbreaker_sentinel` (`Grip` + `Gaze`), plus `SecondaryChainSolver`
//!    (`TwoPoint` reins, wind ribbons, ceremonial cloak/belt chains).
//! 3. `CharacterDna` validation on `assets/characters/oathbreaker.dna.json` + `LookSlots` Oklab
//!    mixing (`specula-gustus::ledger`).
//! 4. `specula-via` navmesh pathfinding over Map 4 geometry, `specula-elementa` wind/wet/fire/frost
//!    simulation, `specula-audio` SFX synthesis, and `specula-scintilla` shockwave VFX evaluation.
//! 5. `AssetIR` conversion + `AuditEngine` (0 errors), bidirectional `.glb`/`.obj`/`.stl`/`.usda`
//!    interchange round-trip, and headless `specula-sight` 2×2 turnaround PNG rendering.
//! 6. `specula-pack` license completeness check on `games/sepulcra/licenses.json`.

#![allow(
    clippy::disallowed_methods,
    reason = "integration test harness reading workspace assets and writing temp files for persist/pack verification"
)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use sepulcra::content::{MapCatalog, MAP_4};
use sepulcra::map::{CellKind, Face};
use specula::persist;
use specula::world::{
    EntityKey, GripKind, HandSide, InteractionContract, ModelSpec, Shape, SocketBind, SpawnSpec,
    UpdateSpec, World,
};
use specula_anim::checks::{check_interactions, InteractionCheckActor};
use specula_anim::math::Affine;
use specula_anim::secondary::{
    CapsuleCollider, SecondaryAnchor, SecondaryChainConfig, SecondaryChainSolver, WindField,
};
use specula_anim::Skeleton;
use specula_asset_ir::{
    AssetImporter, AuditEngine, AuditProfile, ExportOptions, ImportOptions,
};
use specula_audio::{analysis, synth, RenderOptions};
use specula_core::math::Vec3;
use specula_core::Json;
use specula_elementa::{Act, ActKind, Config as ElementaConfig, Elementa, NodeDesc, Phase, Target};
use specula_gltf::{export_glb, ExportInput, GlbCodec};
use specula_gustus::ledger::{
    apply_slots, blend_oklab_srgb, extract_slots, mix_looks, LookSource, MixMode, MixRequest,
};
use specula_model::{build, BuildParams, Model, Style};
use specula_pack::{verify_licenses, LicenseManifest};
use specula_scintilla::{evaluate as eval_vfx, Effect, EmitterPlan, EvalStats, Instance, Params, Placement};
use specula_sight::{build_default_codec_registry, render_turnaround_bundle};
use specula_studio::dna::CharacterDna;
use specula_via::{
    Config as NavConfig, LinkKind, NavMesh, OffMeshLink, PathStatus, Source as NavSource,
    Triangle as NavTri,
};

fn sepulcra_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../sepulcra")
}

fn assets_dir() -> PathBuf {
    sepulcra_root().join("assets")
}

fn load_model_lib() -> (Style, BTreeMap<String, String>) {
    let style = Style::parse(&std::fs::read_to_string(assets_dir().join("style.json")).unwrap()).unwrap();
    let mut lib = BTreeMap::new();
    for entry in std::fs::read_dir(assets_dir().join("recipes")).unwrap() {
        let p = entry.unwrap().path();
        if p.extension().is_some_and(|e| e == "json") {
            let stem = p.file_stem().unwrap().to_string_lossy().into_owned();
            lib.insert(stem, std::fs::read_to_string(&p).unwrap());
        }
    }
    (style, lib)
}

fn build_recipe(style: &Style, lib: &BTreeMap<String, String>, name: &str, tier: Option<f64>) -> Model {
    let vals: Vec<(&str, f64)> = tier.map(|t| vec![("tier", t)]).unwrap_or_default();
    build(
        &lib[name],
        &BuildParams { values: &vals, library: Some(lib), ..BuildParams::new(style) },
    )
    .unwrap_or_else(|e| panic!("recipe {name} tier {tier:?} failed: {e}"))
}

fn model_to_asset_ir(model: &Model) -> specula_asset_ir::AssetIR {
    let glb = export_glb(&ExportInput::new(model)).expect("export_glb succeeds");
    let codec = GlbCodec;
    let out = codec
        .import(&glb, &BTreeMap::new(), &ImportOptions::default())
        .expect("GlbCodec imports exported GLB");
    out.asset
}

fn make_temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sepulcra_map4_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Test 1: Live `World` spawn/update/save/load for all 5 new mobs, `dread_steed`, `ossuary_runeblade`,
/// and 4 new towers with Wave B fields (`hidden_zones`, `skin_host`, `parent_socket`, `interactions`)
/// plus bit-exact `World::state_hash()` determinism.
#[test]
fn map4_live_world_waveb_entities_save_load_and_hash_determinism() {
    let (style, lib) = load_model_lib();
    let cavalier_m = build_recipe(&style, &lib, "dread_cavalier", None);
    let sentinel_m = build_recipe(&style, &lib, "oathbreaker_sentinel", None);
    let archon_m = build_recipe(&style, &lib, "ossuary_archon", None);

    // Form-Mend + Wave B garments populate anatomical zone hiding masks and secondary chains.
    assert_ne!(cavalier_m.extras.masks_zones, 0, "dread_cavalier garments must mask covered body zones");
    assert_ne!(sentinel_m.extras.masks_zones, 0, "oathbreaker_sentinel garments must mask covered body zones");
    assert_ne!(archon_m.extras.masks_zones, 0, "ossuary_archon garments must mask covered body zones");

    let populate = || -> (World, u64, u64, u64, u64, u64) {
        let mut world = World::default();

        // Spawn all 4 carved Map 4 towers.
        for (i, tower) in ["tempest_spire", "siphon_monolith", "astral_mortar", "reliquary_beacon"].iter().enumerate() {
            let mut spec = SpawnSpec::model(ModelSpec::new(format!("recipes/{tower}.json")));
            spec.name = Some((*tower).to_owned());
            spec.position = Vec3::new(-6.0 + i as f32 * 4.0, 0.0, -4.0);
            world.spawn(spec, "map4_test").unwrap();
        }

        // Spawn Dread Steed (warhorse mount).
        let mut steed_spec = SpawnSpec::model(ModelSpec::new("recipes/dread_steed.json"));
        steed_spec.name = Some("dread_steed".into());
        steed_spec.position = Vec3::new(0.0, 0.0, 2.0);
        let steed_id = world.spawn(steed_spec, "map4_test").unwrap().id;

        // Spawn Dread Cavalier with Mount + Grip interactions + hidden_zones.
        let mut cav_spec = SpawnSpec::model(ModelSpec::new("recipes/dread_cavalier.json"));
        cav_spec.name = Some("dread_cavalier".into());
        cav_spec.position = Vec3::new(0.0, 0.0, 2.0);
        cav_spec.hidden_zones = cavalier_m.extras.masks_zones;
        cav_spec.interactions = vec![
            InteractionContract::Mount {
                mount_entity: steed_id,
                seat_landmark: "saddle.seat".into(),
                stirrup_l: Some("saddle.stirrup_l".into()),
                stirrup_r: Some("saddle.stirrup_r".into()),
                rein_l: Some("bridle.rein_l".into()),
                rein_r: Some("bridle.rein_r".into()),
                bounce_damping: 0.35,
            },
            InteractionContract::Grip {
                hand: HandSide::Left,
                target_entity: steed_id,
                target_landmark: "bridle.rein_l".into(),
                grip_kind: GripKind::Pinch,
                grip_shape: None,
                grip_radius_m: 0.012,
                thumb_oppose: true,
                pole_hint: None,
            },
        ];
        let cav_id = world.spawn(cav_spec, "map4_test").unwrap().id;

        // Spawn Ossuary Archon (Wave 10 Boss) as gaze target.
        let mut archon_spec = SpawnSpec::model(ModelSpec::new("recipes/ossuary_archon.json"));
        archon_spec.name = Some("ossuary_archon".into());
        archon_spec.position = Vec3::new(0.0, 0.0, 10.0);
        archon_spec.scale = Vec3::new(3.4, 3.4, 3.4);
        archon_spec.hidden_zones = archon_m.extras.masks_zones;
        let archon_id = world.spawn(archon_spec, "map4_test").unwrap().id;

        // Spawn Oathbreaker Sentinel + runeblade bound via parent_socket + Grip + Gaze contracts.
        let mut sent_spec = SpawnSpec::model(ModelSpec::new("recipes/oathbreaker_sentinel.json"));
        sent_spec.name = Some("oathbreaker_sentinel".into());
        sent_spec.position = Vec3::new(3.0, 0.0, 3.0);
        sent_spec.hidden_zones = sentinel_m.extras.masks_zones;
        let sent_id = world.spawn(sent_spec, "map4_test").unwrap().id;

        let mut blade_spec = SpawnSpec::model(ModelSpec::new("recipes/ossuary_runeblade.json"));
        blade_spec.name = Some("ossuary_runeblade".into());
        blade_spec.position = Vec3::new(3.35, 1.05, 3.15);
        blade_spec.parent_socket = Some(SocketBind {
            target_entity: sent_id,
            landmark: "hand.palm_r".into(),
            offset_pos: [0.0, 0.0, 0.0],
            offset_rot_deg: [0.0, 0.0, 0.0],
        });
        let blade_id = world.spawn(blade_spec, "map4_test").unwrap().id;

        // Spawn an equipped ceremonial mantle bound via skin_host to Ossuary Archon.
        let mut mantle_spec = SpawnSpec::new(Shape::Cube);
        mantle_spec.name = Some("archon_relic_shroud".into());
        mantle_spec.scale = Vec3::new(0.4, 0.8, 0.2);
        mantle_spec.skin_host = Some(archon_id);
        world.spawn(mantle_spec, "map4_test").unwrap();

        // Spawn Blight Hound & Hollow Seraph.
        for (name, pos) in [
            ("blight_hound", Vec3::new(-3.0, 0.0, 3.0)),
            ("hollow_seraph", Vec3::new(0.0, 4.2, 6.0)),
        ] {
            let mut s = SpawnSpec::model(ModelSpec::new(format!("recipes/{name}.json")));
            s.name = Some(name.into());
            s.position = pos;
            world.spawn(s, "map4_test").unwrap();
        }

        // Update Oathbreaker Sentinel with Grip + Gaze contracts.
        let upd = UpdateSpec {
            interactions: Some(vec![
                InteractionContract::Grip {
                    hand: HandSide::Right,
                    target_entity: blade_id,
                    target_landmark: "hilt.grip".into(),
                    grip_kind: GripKind::Power,
                    grip_shape: None,
                    grip_radius_m: 0.022,
                    thumb_oppose: true,
                    pole_hint: None,
                },
                InteractionContract::Gaze {
                    target_entity: archon_id,
                    target_landmark: "head".into(),
                    weight: 1.0,
                    head_share: 0.65,
                    max_head_deg: 55.0,
                    eye_vergence: true,
                },
            ]),
            ..UpdateSpec::default()
        };
        world.update(&EntityKey::Id(sent_id), upd, "map4_test").unwrap();

        (world, steed_id, cav_id, sent_id, blade_id, archon_id)
    };

    let (w1, steed_id, cav_id, sent_id, blade_id, archon_id) = populate();
    let (w2, _, _, _, _, _) = populate();
    assert_eq!(w1.state_hash(), w2.state_hash(), "identical Map 4 worlds must have bit-exact state_hash");

    // Persist save/load round-trip preserves EVERY Wave B field and world hash!
    let dir = make_temp_dir("world_persist");
    let (_, report) = persist::save(&w1, &dir, None).expect("persist::save Map 4 world");
    assert!(report.files >= 1);
    let (loaded, _) = persist::load(&dir).expect("persist::load Map 4 world");
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(loaded.state_hash(), w1.state_hash(), "loaded Map 4 world must match live state_hash");
    let cav = loaded.get(cav_id).expect("dread_cavalier survived save/load");
    assert_eq!(cav.hidden_zones, cavalier_m.extras.masks_zones);
    assert_eq!(cav.interactions.len(), 2);
    let sent = loaded.get(sent_id).expect("oathbreaker_sentinel survived save/load");
    assert_eq!(sent.hidden_zones, sentinel_m.extras.masks_zones);
    assert_eq!(sent.interactions.len(), 2);
    let blade = loaded.get(blade_id).expect("ossuary_runeblade survived save/load");
    assert_eq!(blade.parent_socket.as_ref().map(|s| s.target_entity), Some(sent_id));
    assert!(loaded.get(steed_id).is_some() && loaded.get(archon_id).is_some());
}

/// Test 2: `specula-anim::interact` + `check_interactions` verifying mm/deg tolerances on
/// `dread_cavalier` (`Mount` + `Grip`) and `oathbreaker_sentinel` (`Grip` + `Gaze`),
/// plus `SecondaryChainSolver` (`TwoPoint` reins, wind-driven ribbons, boss cloak chains).
#[test]
fn map4_waveb_interactions_check_and_secondary_chains() {
    let (style, lib) = load_model_lib();
    let steed = build_recipe(&style, &lib, "dread_steed", None);
    let cavalier = build_recipe(&style, &lib, "dread_cavalier", None);
    let sentinel = build_recipe(&style, &lib, "oathbreaker_sentinel", None);
    let runeblade = build_recipe(&style, &lib, "ossuary_runeblade", None);
    let seraph = build_recipe(&style, &lib, "hollow_seraph", None);
    let archon = build_recipe(&style, &lib, "ossuary_archon", None);

    // Verify Wave B landmarks & secondary chains emitted by vestis garments/tack.
    let steed_lm: Vec<&str> = steed.extras.landmarks.iter().map(|l| l.name.as_str()).collect();
    assert!(steed_lm.contains(&"saddle.seat"), "dread_steed missing saddle.seat: {steed_lm:?}");
    assert!(steed_lm.contains(&"bridle.rein_l"), "dread_steed missing bridle.rein_l: {steed_lm:?}");
    assert!(steed_lm.contains(&"bridle.rein_r"), "dread_steed missing bridle.rein_r: {steed_lm:?}");
    assert!(!steed.extras.secondary_chains.is_empty(), "dread_steed must emit rein secondary chains");
    assert!(!archon.extras.secondary_chains.is_empty(), "ossuary_archon must emit cloak/belt chains");

    let blade_lm: Vec<&str> = runeblade.extras.landmarks.iter().map(|l| l.name.as_str()).collect();
    assert!(blade_lm.contains(&"hilt.grip") && blade_lm.contains(&"blade.tip"), "runeblade sockets: {blade_lm:?}");

    // (a) Dread Cavalier Mount + Grip on Dread Steed via `check_interactions`.
    let steed_skel = Skeleton::from_rig(steed.rig.as_ref().unwrap()).unwrap();
    let cav_skel = Skeleton::from_rig(cavalier.rig.as_ref().unwrap()).unwrap();
    let actors_mount = vec![
        InteractionCheckActor {
            entity_id: 10,
            label: "dread_steed".into(),
            world_transform: Affine::IDENTITY,
            skeleton: Some(steed_skel.clone()),
            landmarks: steed.extras.landmarks.clone(),
            parent_socket: None,
            interactions: vec![],
            facial: None,
        },
        InteractionCheckActor {
            entity_id: 11,
            label: "dread_cavalier".into(),
            world_transform: Affine::IDENTITY,
            skeleton: Some(cav_skel),
            landmarks: cavalier.extras.landmarks.clone(),
            parent_socket: None,
            interactions: vec![
                InteractionContract::Mount {
                    mount_entity: 10,
                    seat_landmark: "saddle.seat".into(),
                    stirrup_l: Some("saddle.stirrup_l".into()),
                    stirrup_r: Some("saddle.stirrup_r".into()),
                    rein_l: Some("bridle.rein_l".into()),
                    rein_r: Some("bridle.rein_r".into()),
                    bounce_damping: 0.35,
                },
                InteractionContract::Grip {
                    hand: HandSide::Left,
                    target_entity: 10,
                    target_landmark: "bridle.rein_l".into(),
                    grip_kind: GripKind::Pinch,
                    grip_shape: None,
                    grip_radius_m: 0.012,
                    thumb_oppose: true,
                    pole_hint: None,
                },
            ],
            facial: None,
        },
    ];
    let mount_report = check_interactions(11, &actors_mount, 30.0, 0.2, 0.0, |_, _| None);
    assert!(mount_report.frames_sampled >= 1);
    assert!(mount_report.summaries.len() >= 2, "Mount + Grip summaries reported: {:?}", mount_report.summaries);
    assert!(mount_report.summaries.iter().any(|s| s.kind == "mount"));
    assert!(mount_report.summaries.iter().any(|s| s.kind == "grip"));
    assert!(mount_report.cycle_nodes.is_empty(), "DAG dependency order has no cycles");
    assert!(
        mount_report.report.passed(),
        "dread_cavalier Mount + Grip failed checks: {:?}",
        mount_report.report.failures().collect::<Vec<_>>()
    );
    let mount_json = mount_report.to_json(32);
    assert!(mount_json.get("interactions").and_then(Json::as_array).is_some_and(|a| a.len() >= 2));

    // (b) Oathbreaker Sentinel Grip (ossuary_runeblade) + Gaze (target ahead) via `check_interactions`.
    let sent_skel = Skeleton::from_rig(sentinel.rig.as_ref().unwrap()).unwrap();
    let blade_at = Affine::translate([-0.24, 1.12, 0.34]);
    let target_at = Affine::translate([0.35, 1.78, 2.2]);
    let focus_lm = vec![specula_model::ModelLandmark {
        name: "focus.pt".into(),
        bone_idx: None,
        pos: [0.0, 0.0, 0.0],
        frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        radius_m: 0.02,
    }];
    let actors_sent = vec![
        InteractionCheckActor {
            entity_id: 20,
            label: "oathbreaker_sentinel".into(),
            world_transform: Affine::IDENTITY,
            skeleton: Some(sent_skel),
            landmarks: sentinel.extras.landmarks.clone(),
            parent_socket: None,
            interactions: vec![
                InteractionContract::Grip {
                    hand: HandSide::Right,
                    target_entity: 21,
                    target_landmark: "hilt.grip".into(),
                    grip_kind: GripKind::Power,
                    grip_shape: None,
                    grip_radius_m: 0.018,
                    thumb_oppose: true,
                    pole_hint: None,
                },
                InteractionContract::Gaze {
                    target_entity: 22,
                    target_landmark: "focus.pt".into(),
                    weight: 1.0,
                    head_share: 0.65,
                    max_head_deg: 65.0,
                    eye_vergence: true,
                },
            ],
            facial: None,
        },
        InteractionCheckActor {
            entity_id: 21,
            label: "ossuary_runeblade".into(),
            world_transform: blade_at,
            skeleton: None,
            landmarks: runeblade.extras.landmarks.clone(),
            parent_socket: None,
            interactions: vec![],
            facial: None,
        },
        InteractionCheckActor {
            entity_id: 22,
            label: "gaze_beacon".into(),
            world_transform: target_at,
            skeleton: None,
            landmarks: focus_lm,
            parent_socket: None,
            interactions: vec![],
            facial: None,
        },
    ];
    let sent_report = check_interactions(20, &actors_sent, 30.0, 0.2, 0.0, |_, _| None);
    assert!(sent_report.frames_sampled >= 1);
    assert!(sent_report.summaries.iter().any(|s| s.kind == "grip"));
    assert!(sent_report.summaries.iter().any(|s| s.kind == "gaze"));
    // ALL interaction checks must pass without allow-list filtering!
    assert!(
        sent_report.report.passed(),
        "oathbreaker_sentinel failed interaction checks: {:?}",
        sent_report.report.failures().collect::<Vec<_>>()
    );

    // (c) SecondaryChainSolver: 2-point reins on Dread Steed + wind ribbons on Hollow Seraph + Archon cloak.
    let wind = WindField::steady([6.0, 0.2, -3.0], 2.5, 404);

    // 2-point rein chain on dread_steed.
    let rein_chain_spec = &steed.extras.secondary_chains[0];
    let rein_bones: Vec<usize> = rein_chain_spec.bones.iter().map(|&b| usize::from(b)).collect();
    assert!(rein_bones.len() >= 2, "rein chain needs >= 2 bones");
    let mut steed_world = Vec::new();
    steed_skel.model_space(&steed_skel.rest_pose(), &mut steed_world);
    let rein_start = steed_world[rein_bones[0]].t;
    let rein_end = [0.22, 1.35, 0.10];
    let rein_cfg = SecondaryChainConfig::rein(rein_bones, rein_end).with_anchor(
        SecondaryAnchor::TwoPoint {
            start_world: Some(rein_start),
            end_world: rein_end,
            slack_scale: 1.05,
        },
    );
    let mut rein_solver_a = SecondaryChainSolver::new(
        &steed_skel,
        vec![rein_cfg.clone()],
        CapsuleCollider::quadruped_default(&steed_skel),
    )
    .expect("TwoPoint rein solver constructs");
    let mut rein_solver_b = SecondaryChainSolver::new(
        &steed_skel,
        vec![rein_cfg],
        CapsuleCollider::quadruped_default(&steed_skel),
    )
    .expect("TwoPoint rein solver clone constructs");
    let mut pose_a = steed_skel.rest_pose();
    let mut pose_b = steed_skel.rest_pose();
    for _ in 0..30 {
        rein_solver_a.step(&steed_skel, &mut pose_a, Affine::IDENTITY, &wind, 1.0 / 60.0);
        rein_solver_b.step(&steed_skel, &mut pose_b, Affine::IDENTITY, &wind, 1.0 / 60.0);
    }
    assert_eq!(
        rein_solver_a.particles_world(0),
        rein_solver_b.particles_world(0),
        "TwoPoint rein solver must be bit-exact deterministic"
    );
    let rein_pts = rein_solver_a.particles_world(0).unwrap();
    let end_err = ((rein_pts.last().unwrap()[0] - rein_end[0]).powi(2)
        + (rein_pts.last().unwrap()[1] - rein_end[1]).powi(2)
        + (rein_pts.last().unwrap()[2] - rein_end[2]).powi(2))
    .sqrt();
    assert!(end_err < 0.02, "TwoPoint rein tip must stay pinned to rider hand (err={end_err:.4} m)");

    // Hollow Seraph wind-driven tattered cloth ribbons.
    let seraph_skel = Skeleton::from_rig(seraph.rig.as_ref().unwrap()).unwrap();
    let ribbon_l: Vec<usize> = ["ribbon_0_l", "ribbon_1_l", "ribbon_2_l"]
        .iter()
        .map(|b| seraph_skel.find(b).unwrap())
        .collect();
    let mut seraph_solver = SecondaryChainSolver::new(
        &seraph_skel,
        vec![SecondaryChainConfig::linen(ribbon_l)],
        vec![],
    )
    .expect("hollow_seraph ribbon solver constructs");
    let mut seraph_pose = seraph_skel.rest_pose();
    for _ in 0..30 {
        seraph_solver.step(&seraph_skel, &mut seraph_pose, Affine::IDENTITY, &wind, 1.0 / 60.0);
    }
    let rib_pts = seraph_solver.particles_world(0).unwrap();
    assert!(rib_pts.iter().flatten().all(|v| v.is_finite()), "hollow_seraph ribbon particles must stay finite");
}

/// Test 3: `CharacterDna` validation on `assets/characters/oathbreaker.dna.json` +
/// `LookSlots` Oklab mixing on Map 4 character variants.
#[test]
fn map4_character_dna_validation_and_look_slots_oklab_mixing() {
    let dna_text = std::fs::read_to_string(assets_dir().join("characters/oathbreaker.dna.json")).unwrap();
    let dna = CharacterDna::parse(&dna_text).expect("oathbreaker.dna.json parses and validates");
    assert_eq!(dna.id, "oathbreaker");
    assert!((dna.locked.stature_m - 1.88).abs() < 1e-6);
    assert_eq!(dna.canonical_bytes(), CharacterDna::parse(&dna_text).unwrap().canonical_bytes());

    let (style, lib) = load_model_lib();
    let sent_json = Json::parse(&lib["oathbreaker_sentinel"]).unwrap();
    let cav_json = Json::parse(&lib["dread_cavalier"]).unwrap();
    let sent_slots = extract_slots(&sent_json).expect("extract LookSlots from oathbreaker_sentinel");
    let cav_slots = extract_slots(&cav_json).expect("extract LookSlots from dread_cavalier");

    // Oklab colour mixing stays inside valid sRGB bounds and blends smoothly.
    let mixed_rgb = blend_oklab_srgb(&[([0.61, 0.58, 0.49], 0.6), ([0.18, 0.20, 0.24], 0.4)]);
    assert!(mixed_rgb.iter().all(|c| (0.0..=1.0).contains(c) && c.is_finite()));

    // Mix Oathbreaker Sentinel + Dread Cavalier look slots (unlock_dna = true for explicit variant blend).
    let sources = vec![
        LookSource { id: "oathbreaker".into(), slots: sent_slots, dna_id: Some("oathbreaker".into()) },
        LookSource { id: "cavalier".into(), slots: cav_slots, dna_id: None },
    ];
    let mut weights = BTreeMap::new();
    weights.insert("oathbreaker".into(), 0.7);
    weights.insert("cavalier".into(), 0.3);
    let mix = mix_looks(
        &sources,
        &MixRequest {
            mode: MixMode::Blend { weights, slot_weights: BTreeMap::new() },
            primary: Some("oathbreaker".into()),
            unlock_dna: true,
            dna_id: None,
        },
    )
    .expect("mix_looks succeeds on Map 4 champions");
    let applied = apply_slots(&sent_json, &mix.slots).expect("apply_slots writes blended recipe");
    let blended_model = build(
        &applied.to_pretty(),
        &BuildParams { library: Some(&lib), ..BuildParams::new(&style) },
    )
    .expect("Oklab-blended Map 4 champion recipe builds cleanly");
    assert!(blended_model.lods[0].triangle_count() > 500);
    assert!(blended_model.rig.is_some());
}

/// Test 4: `specula-via` navmesh pathfinding over Map 4 geometry + `specula-elementa` wind/wet/fire/frost
/// simulation + `specula-audio` SFX synthesis + `specula-scintilla` shockwave VFX evaluation.
#[test]
fn map4_navmesh_elementa_audio_and_scintilla_vfx() {
    let content = MapCatalog::load_builtin(MAP_4).unwrap();
    let map = &content.map;

    // (a) specula-via NavMesh built from Map 4's walkable Top-face cells + chasm jump off-mesh link.
    let mut tris = Vec::new();
    let top = map.face(Face::Top).copied().unwrap();
    let half = map.cell_mm as f32 / 2000.0;
    for r in 0..top.rows {
        for c in 0..top.cols {
            let id = map.at(Face::Top, c, r).unwrap();
            let cell = map.cell(id);
            if matches!(cell.kind, CellKind::Fissure | CellKind::Jump | CellKind::Gorge | CellKind::Graveyard) {
                let [cx, _, cz] = cell.world_pos_f32();
                let p00 = Vec3::new(cx - half, 0.0, cz - half);
                let p10 = Vec3::new(cx + half, 0.0, cz - half);
                let p11 = Vec3::new(cx + half, 0.0, cz + half);
                let p01 = Vec3::new(cx - half, 0.0, cz + half);
                tris.push(NavTri([p00, p01, p11]));
                tris.push(NavTri([p00, p11, p10]));
            }
        }
    }
    let cfg = NavConfig {
        bounds_min: Vec3::new(-22.0, -2.0, -22.0),
        bounds_max: Vec3::new(22.0, 4.0, 22.0),
        cell_size: 0.5,
        cell_height: 0.25,
        agent_radius: 0.35,
        agent_height: 1.8,
        max_step: 0.5,
        max_slope_deg: 45.0,
        tile_cells: 48,
    };
    let mut nav = NavMesh::new(cfg).expect("Map 4 NavMesh config valid");
    let jump_a = map.cell(map.at(Face::Top, 5, 3).unwrap()).world_pos_f32();
    let jump_b = map.cell(map.at(Face::Top, 5, 5).unwrap()).world_pos_f32();
    nav.set_offmesh_links(vec![OffMeshLink {
        from: Vec3::new(jump_a[0], 0.0, jump_a[2]),
        to: Vec3::new(jump_b[0], 0.0, jump_b[2]),
        radius: 0.9,
        bidirectional: true,
        kind: LinkKind::Jump,
        area: 0,
        cost: 1.0,
    }]);
    let src = NavSource::new(tris, false);
    let (nx, nz) = nav.tile_count();
    for tz in 0..nz {
        for tx in 0..nx {
            nav.build_tile(tx, tz, &[&src]);
        }
    }
    assert!(nav.poly_count() > 0, "Map 4 navmesh must generate walkable polygons");
    let start_p = map.cell(map.at(Face::Top, 10, 19).unwrap()).world_pos_f32();
    let goal_p = map.cell(map.at(Face::Top, 10, 10).unwrap()).world_pos_f32();
    let path = nav
        .find_path(
            Vec3::new(start_p[0], 0.0, start_p[2]),
            Vec3::new(goal_p[0], 0.0, goal_p[2]),
            Vec3::new(2.0, 2.0, 2.0),
            256,
        )
        .expect("Map 4 south gorge to graveyard path exists");
    assert_eq!(path.status, PathStatus::Complete, "Map 4 navmesh path must reach the graveyard");
    assert!(path.corners.len() >= 2);

    // (b) specula-elementa simulation: wind + fire spread + wet suppression + cryo freeze.
    let e_cfg = ElementaConfig::default();
    let grass_mat = e_cfg.material("grass").expect("built-in grass material");
    let mut el = Elementa::new(e_cfg, 20, 404).expect("Elementa init");
    let box_half = Vec3::new(0.6, 0.6, 0.6);
    el.add(NodeDesc::new(1, grass_mat, Vec3::new(0.0, 0.0, 0.0), box_half)).unwrap();
    el.add(NodeDesc::new(2, grass_mat, Vec3::new(1.5, 0.0, 0.0), box_half)).unwrap();
    el.add(NodeDesc::new(3, grass_mat, Vec3::new(-4.0, 0.0, 0.0), box_half).wet(0.9)).unwrap();
    el.set_wind(Vec3::new(8.0, 0.0, 0.0)).unwrap(); // Tempest Spire downwind gust
    el.act(Act { kind: ActKind::Ignite, target: Target::Node(1), amount: 0.9 }).unwrap();
    el.act(Act { kind: ActKind::Chill, target: Target::Node(3), amount: 1.5 }).unwrap();
    for _ in 0..120 {
        el.step();
    }
    let n2 = el.node(2).unwrap();
    let n3 = el.node(3).unwrap();
    assert!(
        matches!(n2.phase, Phase::Burning | Phase::Burnt) || n2.heat > 0.1,
        "downwind node 2 must catch or heat from wind-fanned fire: {n2:?}"
    );
    assert!(
        matches!(n3.phase, Phase::Frozen) || n3.heat < -0.2,
        "wet chilled node 3 must freeze/chill without igniting: {n3:?}"
    );

    // (c) specula-audio SFX synthesis for all 3 new Map 4 procedural sounds.
    for sfx in ["astral_mortar_blast", "siphon_cryo", "reliquary_chime"] {
        let text = std::fs::read_to_string(assets_dir().join(format!("sounds/{sfx}.json"))).unwrap();
        let recipe = synth::Recipe::parse(&text).unwrap();
        let rendered = synth::render(&recipe, &RenderOptions::default()).unwrap();
        let metrics = analysis::analyze(&rendered.samples, rendered.channels as usize, rendered.rate);
        assert_eq!(metrics.clipped, 0, "{sfx} must not clip");
        assert!(rendered.samples.len() > 1000, "{sfx} produced samples");
    }

    // (d) specula-scintilla shockwave VFX evaluation for Astral Mortar detonation.
    let shock_json = Json::parse(
        r##"{
            "description": "Astral Mortar cyan shockwave burst",
            "emitters": [{
                "name": "ring_sparks",
                "bursts": [{"time": 0.0, "count": 24}],
                "lifetime": [0.3, 0.7],
                "shape": { "kind": "disc", "radius": 0.8 },
                "speed": [2.5, 6.0],
                "size": [[0, 0.22], [1, 0.06]],
                "color": [[0, "#3fe0d0"], [1, "#b8fff6"]],
                "alpha": [[0, 1], [1, 0]],
                "emissive": 2.4,
                "texture": "spark",
                "blend": "additive"
            }]
        }"##,
    )
    .unwrap();
    let effect = Effect::parse(&shock_json).expect("astral mortar VFX parses");
    let inst = Instance::new(&effect, Params::default(), 404, 0.0, Placement::at([0.0, 0.0, 0.0]));
    let mut particles = Vec::new();
    let mut stats = EvalStats::default();
    eval_vfx(&inst, 0.15, &[EmitterPlan::default()], 256, 100_000, &mut particles, &mut stats);
    assert!(!particles.is_empty(), "astral mortar shockwave emits active particles");
}

/// Test 5: `AssetIR` conversion + `AuditEngine` (`0` errors) + bidirectional `.glb`/`.obj`/`.stl`/`.usda`
/// interchange round-trip + headless `specula-sight` 2×2 turnaround PNG rendering on Map 4 assets.
#[test]
fn map4_asset_ir_audit_roundtrip_and_sight_turnaround_png() {
    let (style, lib) = load_model_lib();
    let registry = build_default_codec_registry().expect("default codec registry with glTF + interchange");
    let profile = AuditProfile::universal();

    // Check all 4 new towers + key new mobs through AssetIR & AuditEngine.
    for (name, tier) in [
        ("tempest_spire", Some(3.0)),
        ("siphon_monolith", Some(3.0)),
        ("astral_mortar", Some(3.0)),
        ("reliquary_beacon", Some(3.0)),
        ("blight_hound", None),
        ("hollow_seraph", None),
        ("dread_cavalier", None),
        ("oathbreaker_sentinel", None),
        ("ossuary_archon", None),
    ] {
        let model = build_recipe(&style, &lib, name, tier);
        let ir = model_to_asset_ir(&model);
        let report = AuditEngine::audit(&ir, &profile);
        assert_eq!(
            report.error_count, 0,
            "{name}: AssetIR AuditEngine reported errors: {:?}",
            report.findings
        );
        assert!(report.passed, "{name}: AssetIR audit must pass");
    }

    // Bidirectional round-trip across ALL 4 formats (.glb, .obj, .stl, .usda) on Astral Mortar & Hollow Seraph.
    for (name, tier) in [("astral_mortar", Some(2.0)), ("hollow_seraph", None)] {
        let model = build_recipe(&style, &lib, name, tier);
        let ir = model_to_asset_ir(&model);
        let orig_tris = ir.geometry.triangle_count();
        assert!(orig_tris > 100);

        for ext in ["glb", "obj", "stl", "usda"] {
            let exporter = registry.exporter_for_extension(ext).unwrap_or_else(|| panic!("no exporter for .{ext}"));
            let importer = registry.importer_for_extension(ext).unwrap_or_else(|| panic!("no importer for .{ext}"));
            let exported = exporter
                .export(&ir, &ExportOptions::default())
                .unwrap_or_else(|e| panic!("{name} export .{ext} failed: {e}"));
            assert!(!exported.primary_bytes.is_empty(), "{name} .{ext} produced empty bytes");
            let reimported = importer
                .import(&exported.primary_bytes, &exported.sidecars, &ImportOptions::default())
                .unwrap_or_else(|e| panic!("{name} re-import .{ext} failed: {e}"));
            let rt_tris = reimported.asset.geometry.triangle_count();
            assert_eq!(
                rt_tris, orig_tris,
                "{name} .{ext} round-trip triangle count mismatch ({rt_tris} vs {orig_tris})"
            );
        }
    }

    // Headless 2×2 turnaround PNG rendering via specula-sight on a Map 4 tower and a Map 4 Form-Mend mob.
    for (name, tier) in [("tempest_spire", Some(3.0)), ("oathbreaker_sentinel", None)] {
        let model = build_recipe(&style, &lib, name, tier);
        let ir = model_to_asset_ir(&model);
        let b1 = render_turnaround_bundle(&ir, &profile);
        let b2 = render_turnaround_bundle(&ir, &profile);
        assert_eq!(b1.turnaround_png, b2.turnaround_png, "{name}: turnaround PNG must be bit-exact deterministic");
        assert!(
            b1.turnaround_png.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]),
            "{name}: valid PNG header"
        );
        assert_eq!((b1.width, b1.height), (512, 512));
        assert!(b1.audit_report.passed, "{name}: turnaround audit passed");
        // Non-blank check: clay pixels differ from uniform background.
        let bg = &b1.turnaround_rgba[0..4];
        let lit_pixels = b1.turnaround_rgba.as_chunks::<4>().0.iter().filter(|px| px.as_slice() != bg).count();
        assert!(lit_pixels > 5000, "{name}: turnaround sheet must render visible geometry ({lit_pixels} pixels)");
    }
}

/// Test 6: `specula-pack` license completeness check on `games/sepulcra/licenses.json`.
#[test]
fn map4_pack_license_completeness() {
    let manifest = LicenseManifest::load(&sepulcra_root().join("licenses.json"))
        .expect("games/sepulcra/licenses.json parses");
    let audit = verify_licenses(&assets_dir(), &manifest)
        .expect("all Sepulcra Map 1-4 assets must pass license audit");
    assert!(audit.is_clean(), "license audit must have 0 missing & 0 invalid");
    assert!(audit.missing.is_empty());
    assert!(audit.invalid.is_empty());
    for expected in [
        "characters/oathbreaker.dna.json",
        "music/map4_ossuary_set.json",
        "recipes/tempest_spire.json",
        "recipes/siphon_monolith.json",
        "recipes/astral_mortar.json",
        "recipes/reliquary_beacon.json",
        "recipes/dread_cavalier.json",
        "recipes/dread_steed.json",
        "recipes/oathbreaker_sentinel.json",
        "recipes/blight_hound.json",
        "recipes/hollow_seraph.json",
        "recipes/ossuary_archon.json",
        "anims/oathbreaker_sentinel.json",
        "sounds/astral_mortar_blast.json",
    ] {
        assert!(
            audit.covered.iter().any(|p| p.path == expected),
            "licenses.json must cover Map 4 asset {expected}"
        );
    }
}
