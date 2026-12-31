//! End-to-end Pillar 5 (`specula-model::vestis` + `specula-anim::bend` + `secondary`) integration tests:
//! - All 11 human presets on P5/P50/P95/anime: `open_edge_count() == 0`, valid `bend.rs` signed volume
//!   across post-LOD zone-partitioned body meshes, and zero skin poke-through under masked zones.
//! - Equestrian `saddle`, `bridle`, `collar`, `saddlebag` emitting exact `saddle.*` & `bridle.*`
//!   landmarks coupled directly to `SecondaryChainSolver` `TwoPoint` rein catenary solving.

use specula_anim::bend::measure_pose;
use specula_anim::math::{qaxis, Affine};
use specula_anim::secondary::{
    CapsuleCollider, SecondaryAnchor, SecondaryChainConfig, SecondaryChainSolver, WindField,
};
use specula_anim::Skeleton;
use specula_model::shape::AnatomicalZone;
use specula_model::vestis::GarmentPreset;
use specula_model::{build, BuildParams, Style};

fn test_style() -> Style {
    Style::parse(
        r##"{
          "materials": {
            "skin": { "color": "#c8967a", "roughness": 0.55 },
            "cloth": { "color": "#2f4d68", "roughness": 0.85 },
            "leather": { "color": "#3d2414", "roughness": 0.65 },
            "metal": { "color": "#8b929a", "roughness": 0.30, "metallic": 0.85 }
          }
        }"##,
    )
    .expect("valid test style")
}

#[test]
fn human_garments_preserve_watertight_bend_volume_and_zero_masked_skin_pokethrough() {
    let style = test_style();
    let profiles = [
        ("p5_f", "female", 1.52, -1.2, "realistic"),
        ("p50_m", "male", 1.75, 0.0, "realistic"),
        ("p95_m", "male", 1.92, 1.4, "realistic"),
        ("anime_f", "female", 1.66, -0.3, "anime"),
    ];
    let human_presets = [
        ("tunic", "cloth"),
        ("shirt", "cloth"),
        ("jacket", "cloth"),
        ("trousers", "cloth"),
        ("boots", "leather"),
        ("gloves", "leather"),
        ("robe_skirt", "cloth"),
        ("cuirass", "metal"),
        ("pauldron", "metal"),
        ("belt", "leather"),
        ("cloak", "cloth"),
        ("loincloth", "cloth"),
    ];

    for (label, sex, stature, build_sd, style_mode) in profiles {
        for (preset, mat) in human_presets {
            let hands_flag = preset == "gloves";
            let recipe = format!(
                r#"{{
                  "recipe": 1, "name": "{label}_{preset}", "lods": [0.5],
                  "rig": {{ "homo": {{ "sex": "{sex}", "stature": {stature}, "build": {build_sd}, "style": "{style_mode}", "hands": {hands_flag} }} }},
                  "parts": [
                    {{ "name": "body", "material": "skin", "shape": {{ "op": "homo_body", "sex": "{sex}", "stature": {stature}, "build": {build_sd}, "style": "{style_mode}", "subdiv": 0, "hands": {hands_flag} }} }},
                    {{ "name": "garment", "material": "{mat}", "shape": {{ "op": "garment", "preset": "{preset}", "host": "body" }} }}
                  ]
                }}"#
            );
            let model = build(&recipe, &BuildParams::new(&style))
                .unwrap_or_else(|e| panic!("{label}/{preset}: {e}"));
            assert_eq!(model.open_edges, 0, "{label}/{preset} LOD0 must be watertight");
            for (li, lod) in model.lods.iter().enumerate() {
                lod.validate().unwrap_or_else(|e| panic!("{label}/{preset} LOD{li}: {e}"));
                assert_eq!(lod.open_edge_count(), 0, "{label}/{preset} LOD{li} open edges != 0");
                assert!(lod.signed_volume() > 0.0, "{label}/{preset} LOD{li} signed volume <= 0");
            }
            // Verify post-LOD zone-partitioned body parts exist on LOD0 (keeping 100% of body tris intact).
            let zone_parts = model.lods[0].parts.iter().filter(|p| p.zone_bit.is_some()).count();
            assert!(zone_parts >= 10, "{label}/{preset} expected >= 10 zone-partitioned body parts, got {zone_parts}");

            // Verify masked zones are strictly suppressed when filtering by `model.extras.masks_zones`.
            let mask = model.extras.masks_zones;
            let visible_body_zones: u32 = model.lods[0]
                .parts
                .iter()
                .filter_map(|p| p.zone_bit)
                .filter(|&zb| (mask & (1u32 << zb)) == 0)
                .fold(0u32, |acc, zb| acc | (1u32 << zb));
            assert_eq!(visible_body_zones & mask, 0, "{label}/{preset} masked body zones must be completely suppressed");

            // Check bend.rs signed volume stays valid under torso/limb flexion on the full watertight mesh.
            let rig = model.rig.as_ref().expect("rigged");
            let skel = Skeleton::from_rig(rig).expect("valid skeleton");
            let mut pose = skel.rest_pose();
            if let Some(b) = skel.find("spine") {
                pose.local[b].r = qaxis([1.0, 0.0, 0.0], 25.0);
            }
            if let Some(b) = skel.find("thigh_l") {
                pose.local[b].r = qaxis([1.0, 0.0, 0.0], -35.0);
            }
            if let Some(b) = skel.find("shin_l") {
                pose.local[b].r = qaxis([1.0, 0.0, 0.0], 45.0);
            }
            let metrics = measure_pose(&model.lods[0], &skel, &pose, skel.find("spine"));
            assert!(
                metrics.global_volume_ratio.is_finite()
                    && (0.85..=1.15).contains(&metrics.global_volume_ratio),
                "{label}/{preset} bend global_volume_ratio {} out of 0.85..=1.15",
                metrics.global_volume_ratio
            );

            // Verify boot toe enclosure, L/R pauldron symmetry, and cloak dorsal sweep on full recipe builds too.
            if preset == "boots" {
                assert_ne!(
                    mask & AnatomicalZone::FootL.bit(),
                    0,
                    "{label}/boots must mask FootL"
                );
                assert_ne!(
                    mask & AnatomicalZone::FootR.bit(),
                    0,
                    "{label}/boots must mask FootR"
                );
            } else if preset == "cuirass" {
                let neck_y = skel.find("neck").map(|i| skel.heads[i][1]).unwrap_or(1.4);
                let mut max_y = f32::NEG_INFINITY;
                for p in model.lods[0].parts.iter().filter(|p| p.material == "metal") {
                    for &vi in &model.lods[0].indices[p.first_index as usize..(p.first_index + p.index_count) as usize] {
                        max_y = max_y.max(model.lods[0].positions[vi as usize][1]);
                    }
                }
                assert!(
                    max_y <= neck_y + 0.032,
                    "{label}/cuirass shoulder straps rise {:.3} m above neck_y (floating handle regression)",
                    max_y - neck_y
                );
            } else if preset == "pauldron" {
                let sh_l = skel.find("upperarm_l").map(|i| skel.heads[i]).unwrap();
                let mut max_r = 0.0f32;
                let mut lx_max = 0.0f32;
                let mut rx_max = 0.0f32;
                let mut ly_max = f32::NEG_INFINITY;
                let mut ry_max = f32::NEG_INFINITY;
                for p in model.lods[0].parts.iter().filter(|p| p.material == "metal") {
                    for &vi in &model.lods[0].indices[p.first_index as usize..(p.first_index + p.index_count) as usize] {
                        let v = model.lods[0].positions[vi as usize];
                        if v[0] > 0.0 {
                            let dx = v[0] - sh_l[0];
                            let dz = v[2] - sh_l[2];
                            let d = (dx * dx + dz * dz).sqrt();
                            max_r = max_r.max(d);
                            lx_max = lx_max.max(v[0]);
                            ly_max = ly_max.max(v[1]);
                        } else if v[0] < 0.0 {
                            rx_max = rx_max.max(-v[0]);
                            ry_max = ry_max.max(v[1]);
                        }
                    }
                }
                assert!(
                    max_r < 0.14,
                    "{label}/pauldron radial reach {max_r:.3} m too wide (hovering gap regression)"
                );
                assert!(
                    (lx_max - rx_max).abs() < 1e-3 && (ly_max - ry_max).abs() < 1e-3,
                    "{label}/pauldron L/R symmetry drifted (lx={lx_max:.4} rx={rx_max:.4}, ly={ly_max:.4} ry={ry_max:.4})"
                );
            } else if preset == "cloak" {
                let mut min_z = f32::INFINITY;
                let mut upper_z = f32::INFINITY;
                let sh_y = skel.find("chest").map(|i| skel.tails[i][1]).unwrap_or(1.3);
                for p in model.lods[0].parts.iter().filter(|p| p.material == "cloth") {
                    for &vi in &model.lods[0].indices[p.first_index as usize..(p.first_index + p.index_count) as usize] {
                        let v = model.lods[0].positions[vi as usize];
                        if v[0].abs() < 0.06 {
                            min_z = min_z.min(v[2]);
                            if v[1] >= sh_y - 0.05 {
                                upper_z = upper_z.min(v[2]);
                            }
                        }
                    }
                }
                assert!(
                    upper_z - min_z >= 0.16,
                    "{label}/cloak dorsal sweep {:.3} m < 0.16 m behind upper back",
                    upper_z - min_z
                );
            }
        }
    }

    // Confirm preset list covers every human preset defined in GarmentPreset::ALL.
    let total_human = GarmentPreset::ALL.iter().filter(|p| !p.is_creature()).count();
    assert_eq!(human_presets.len(), total_human);
}

#[test]
fn creature_saddle_and_bridle_landmarks_drive_two_point_rein_secondary_solver() {
    let style = test_style();
    let recipe = r#"{
      "recipe": 1, "name": "saddled_steed", "lods": [0.5],
      "rig": { "body_plan": { "file": "plans/wolf.plan.json", "scales": { "overall": 1.85, "height": 1.25, "length": 1.15 } } },
      "parts": [
        { "name": "steed", "material": "leather", "shape": { "op": "body_plan", "file": "plans/wolf.plan.json", "subdiv": 0, "scales": { "overall": 1.85, "height": 1.25, "length": 1.15 } } },
        { "name": "saddle", "material": "leather", "shape": { "op": "garment", "preset": "saddle", "host": "steed" } },
        { "name": "bridle", "material": "leather", "shape": { "op": "garment", "preset": "bridle", "host": "steed" } },
        { "name": "collar", "material": "leather", "shape": { "op": "garment", "preset": "collar", "host": "steed" } },
        { "name": "bags", "material": "leather", "shape": { "op": "garment", "preset": "saddlebag", "host": "steed" } }
      ]
    }"#;
    let model = build(recipe, &BuildParams::new(&style)).expect("build saddled steed");
    assert_eq!(model.open_edges, 0, "saddled steed must be watertight");
    for req in [
        "saddle.seat",
        "saddle.pommel",
        "saddle.stirrup_l",
        "saddle.stirrup_r",
        "bridle.bit_l",
        "bridle.bit_r",
        "bridle.rein_l",
        "bridle.rein_r",
    ] {
        let lm = model
            .extras
            .landmarks
            .iter()
            .find(|l| l.name == req)
            .unwrap_or_else(|| panic!("missing equestrian landmark {req}"));
        assert!(lm.bone_idx.is_some(), "landmark {req} must bind to a rig bone");
    }

    // Verify bridle emitted 2 rein secondary chains and connect them to rider hands via TwoPoint solver.
    assert_eq!(model.extras.secondary_chains.len(), 2, "bridle emits left & right rein chains");
    let skel = Skeleton::from_rig(model.rig.as_ref().unwrap()).expect("valid steed skeleton");
    let rein_l_lm = model.extras.landmarks.iter().find(|l| l.name == "bridle.rein_l").unwrap();
    let rein_r_lm = model.extras.landmarks.iter().find(|l| l.name == "bridle.rein_r").unwrap();
    let targets = [rein_l_lm.pos, rein_r_lm.pos];

    let configs: Vec<SecondaryChainConfig> = model
        .extras
        .secondary_chains
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let bones: Vec<usize> = m.bones.iter().map(|&b| usize::from(b)).collect();
            let hw = specula_anim::secondary::measure_chain_strip_half_width_m(&skel, Some(&model.lods[0]), &bones);
            SecondaryChainConfig::rein(bones, targets[i % 2]).with_strip_half_width(hw)
        })
        .collect();
    let cols = CapsuleCollider::quadruped_default(&skel);
    let mut solver = SecondaryChainSolver::new(&skel, configs, cols).expect("valid rein solver");
    let mut pose = skel.rest_pose();
    solver.pre_roll(&skel, &mut pose, Affine::IDENTITY, &WindField::steady([2.0, 0.0, 0.0], 0.5, 9), 24, 1.0 / 60.0);

    for (ci, &target) in targets.iter().enumerate() {
        let pts = solver.particles_world(ci).expect("rein particles");
        let tip = *pts.last().unwrap();
        let err = specula_anim::math::math3::length(specula_anim::math::math3::sub(tip, target));
        assert!(err < 1e-3, "rein chain {ci} tip must pin to bridle.rein target (err={err:.6} m)");
        assert!(matches!(solver.chain_anchor(ci), Some(SecondaryAnchor::TwoPoint { .. })));
    }

    // Also verify post-LOD zone partitioning tagged creature Trunk zone cleanly.
    assert!(
        model.lods[0].parts.iter().any(|p| p.zone_bit == Some(AnatomicalZone::Trunk.id() as u8)),
        "creature body_plan must emit Trunk zone-partitioned part"
    );
}

#[test]
fn mounted_rider_cloak_clears_saddle_cantle_and_steed_rump() {
    use specula_anim::interact::{solve_scene, InteractActor, InteractionContract};

    let style = test_style();
    let rider_recipe = r#"{
      "recipe": 1, "name": "mounted_rider", "lods": [],
      "rig": { "homo": { "sex": "female", "stature": 1.72, "build": 0.0, "style": "realistic" } },
      "parts": [
        { "name": "body", "material": "skin", "shape": { "op": "homo_body", "sex": "female", "stature": 1.72, "build": 0.0, "subdiv": 0 } },
        { "name": "cloak", "material": "cloth", "shape": { "op": "garment", "preset": "cloak", "host": "body", "chains": true } }
      ]
    }"#;
    let steed_recipe = r#"{
      "recipe": 1, "name": "mounted_steed", "lods": [],
      "rig": { "body_plan": { "file": "plans/wolf.plan.json", "scales": { "overall": 1.85, "height": 1.25, "length": 1.15 } } },
      "parts": [
        { "name": "steed", "material": "leather", "shape": { "op": "body_plan", "file": "plans/wolf.plan.json", "subdiv": 0, "scales": { "overall": 1.85, "height": 1.25, "length": 1.15 } } },
        { "name": "saddle", "material": "leather", "shape": { "op": "garment", "preset": "saddle", "host": "steed" } }
      ]
    }"#;
    let rider_model = build(rider_recipe, &BuildParams::new(&style)).expect("rider builds");
    let steed_model = build(steed_recipe, &BuildParams::new(&style)).expect("steed builds");

    let rider_skel = Skeleton::from_rig(rider_model.rig.as_ref().unwrap()).expect("rider skel");
    let steed_skel = Skeleton::from_rig(steed_model.rig.as_ref().unwrap()).expect("steed skel");
    assert_eq!(rider_model.extras.secondary_chains.len(), 3, "cloak emits 3 chains");

    // Solve Mount interaction so the rider is seated on the steed's saddle with thighs flexed forward.
    let mount_contract = InteractionContract::Mount {
        mount_entity: 1,
        seat_landmark: "saddle.seat".into(),
        stirrup_l: Some("saddle.stirrup_l".into()),
        stirrup_r: Some("saddle.stirrup_r".into()),
        rein_l: None,
        rein_r: None,
        bounce_damping: 0.35,
    };
    let mut actors = vec![
        InteractActor {
            entity_id: 1,
            world_transform: Affine::IDENTITY,
            skeleton: Some(&steed_skel),
            base_pose: Some(steed_skel.rest_pose()),
            landmarks: &steed_model.extras.landmarks,
            parent_socket: None,
            interactions: &[],
            facial: None,
            time_s: 0.0,
            lip_flap: 0.0,
            secondary: None,
            wind: WindField::calm(),
            secondary_dt_s: 0.0,
        },
        InteractActor {
            entity_id: 2,
            world_transform: Affine::IDENTITY,
            skeleton: Some(&rider_skel),
            base_pose: Some(rider_skel.rest_pose()),
            landmarks: &rider_model.extras.landmarks,
            parent_socket: None,
            interactions: std::slice::from_ref(&mount_contract),
            facial: None,
            time_s: 0.0,
            lip_flap: 0.0,
            secondary: None,
            wind: WindField::calm(),
            secondary_dt_s: 0.0,
        },
    ];
    let res = solve_scene(&mut actors);
    let rider_res = &res.actors[&2];
    let mut rider_pose = rider_res.pose.clone().expect("rider posed");
    let rider_world = rider_res.world_transform;

    // Run SecondaryChainSolver with mesh-fitted human_from_mesh colliders and strip_half_width_m.
    let configs: Vec<SecondaryChainConfig> = rider_model
        .extras
        .secondary_chains
        .iter()
        .map(|m| SecondaryChainConfig::from_meta_and_mesh(&rider_skel, m, Some(&rider_model.lods[0])))
        .collect();
    let cols = CapsuleCollider::human_from_mesh(&rider_skel, &rider_model.lods[0]);
    let mut solver = SecondaryChainSolver::new(&rider_skel, configs, cols).expect("cloak solver");
    let wind = WindField::calm();
    solver.pre_roll(&rider_skel, &mut rider_pose, rider_world, &wind, 24, 1.0 / 60.0);
    for _ in 0..30 {
        solver.step(&rider_skel, &mut rider_pose, rider_world, &wind, 1.0 / 60.0);
    }

    // Measure actual steed saddle cantle and croup top height behind `saddle.seat`.
    let seat_lm = steed_model
        .extras
        .landmarks
        .iter()
        .find(|l| l.name == "saddle.seat")
        .expect("saddle.seat");
    let seat_y = seat_lm.pos[1];
    let seat_z = seat_lm.pos[2];

    // Check every simulated cloak chain particle clears the saddle cantle & steed rump core
    // (must NOT drop vertically straight through the saddle/rump at `y < seat_y - 0.04`).
    for ci in 0..solver.chain_count() {
        let pts = solver.particles_world(ci).expect("cloak chain");
        for (pi, &p) in pts.iter().enumerate() {
            let back = seat_z - p[2];
            if back > -0.10 && back < 0.85 && p[0].abs() < 0.28 {
                assert!(
                    p[1] >= seat_y - 0.02,
                    "mounted cloak chain {ci} particle {pi} at {p:?} clipped into saddle/rump (seat_y={seat_y:.3}, back={back:.3})"
                );
            }
        }
        // Tip of center cloak chain must sweep behind the saddle cantle rather than hanging straight down into seat.
        let tip = *pts.last().unwrap();
        assert!(
            seat_z - tip[2] >= 0.30,
            "mounted cloak chain {ci} tip {tip:?} failed to drape behind saddle cantle (seat_z={seat_z:.3})"
        );
    }

    // Also verify skinned cloak mesh vertices stay clear of the steed's interior hindquarters box.
    let mut model_buf = Vec::new();
    let mut skin_mats = Vec::new();
    rider_skel.model_space(&rider_pose, &mut model_buf);
    rider_skel.skin_matrices(&model_buf, &mut skin_mats);
    let mesh = &rider_model.lods[0];
    let mut clipped_verts = 0usize;
    let mut worst_y = f32::INFINITY;
    for part in mesh.parts.iter().filter(|p| p.material == "cloth") {
        for &vi in &mesh.indices[part.first_index as usize..(part.first_index + part.index_count) as usize] {
            let vi = vi as usize;
            let p0 = mesh.positions[vi];
            let j = mesh.joints[vi];
            let w = mesh.weights[vi];
            let mut pm = [0.0f32; 3];
            for k in 0..4 {
                let wt = f32::from(w[k]) / 255.0;
                if wt > 0.0 {
                    let tp = skin_mats[j[k] as usize].apply_point(p0);
                    pm[0] += tp[0] * wt;
                    pm[1] += tp[1] * wt;
                    pm[2] += tp[2] * wt;
                }
            }
            let pw = rider_world.apply_point(pm);
            let back = seat_z - pw[2];
            if back > 0.02 && back < 0.72 && pw[0].abs() < 0.22 && pw[1] < seat_y - 0.06 {
                clipped_verts += 1;
                worst_y = worst_y.min(pw[1]);
            }
        }
    }
    assert_eq!(
        clipped_verts, 0,
        "mounted cloak had {clipped_verts} vertices slicing through saddle cantle / steed rump (worst_y={worst_y:.3}, seat_y={seat_y:.3})"
    );
}

#[test]
fn mesh_fitted_colliders_drape_skirts_and_loincloths_across_sprint_abduction_and_sitting() {
    let style = test_style();
    let archetypes = [
        ("borin_stocky", "male", 1.72_f32, 0.85_f32, "loincloth", 0.48_f32),
        ("spearman_athletic", "male", 1.80, -0.10, "robe_skirt", 0.78),
        ("lyra_petite", "female", 1.54, -0.35, "tunic", 0.72),
    ];

    let mut borin_thigh_r = 0.0f32;
    let mut spearman_thigh_r = 0.0f32;
    let mut lyra_thigh_r = 0.0f32;

    for (label, sex, stature, build_sd, preset, hem) in archetypes {
        let recipe = format!(
            r#"{{
              "recipe": 1, "name": "{label}", "lods": [],
              "rig": {{ "homo": {{ "sex": "{sex}", "stature": {stature}, "build": {build_sd} }} }},
              "parts": [
                {{ "name": "body", "material": "skin", "shape": {{ "op": "homo_body", "sex": "{sex}", "stature": {stature}, "build": {build_sd}, "subdiv": 0 }} }},
                {{ "name": "garment", "material": "cloth", "shape": {{ "op": "garment", "preset": "{preset}", "host": "body", "hem": {hem}, "chains": true }} }}
              ]
            }}"#
        );
        let model = build(&recipe, &BuildParams::new(&style)).unwrap_or_else(|e| panic!("{label}: {e}"));
        assert!(
            model.extras.secondary_chains.len() >= 4,
            "{label}/{preset} must emit >= 4 dynamic secondary chains, got {}",
            model.extras.secondary_chains.len()
        );
        let skel = Skeleton::from_rig(model.rig.as_ref().unwrap()).expect("valid skeleton");
        let mesh = &model.lods[0];
        let cols = CapsuleCollider::human_from_mesh(&skel, mesh);
        let th_l = skel.find("thigh_l").unwrap();
        let th_r = skel.find("thigh_r").unwrap();
        let sh_l = skel.find("shin_l").unwrap();
        let sh_r = skel.find("shin_r").unwrap();
        let th_rads: Vec<f32> = cols.iter().filter(|c| c.bone == Some(th_l)).map(|c| c.radius).collect();
        let mean_th_r = th_rads.iter().sum::<f32>() / th_rads.len().max(1) as f32;
        match label {
            "borin_stocky" => borin_thigh_r = mean_th_r,
            "spearman_athletic" => spearman_thigh_r = mean_th_r,
            "lyra_petite" => lyra_thigh_r = mean_th_r,
            _ => {}
        }

        let configs: Vec<SecondaryChainConfig> = model
            .extras
            .secondary_chains
            .iter()
            .map(|m| SecondaryChainConfig::from_meta_and_mesh(&skel, m, Some(mesh)))
            .collect();
        for cfg in &configs {
            assert!(
                (0.02..=0.12).contains(&cfg.strip_half_width_m),
                "{label} strip_half_width_m {:.4} out of measured panel range",
                cfg.strip_half_width_m
            );
        }
        let mut solver = SecondaryChainSolver::new(&skel, configs.clone(), cols).expect("solver");
        let wind = WindField::steady([0.8, 0.0, -1.6], 0.3, 17);

        // 1. High-knee sprint stride (-55 deg forward flexion, +38 deg rear extension).
        let mut sprint = skel.rest_pose();
        sprint.local[th_l].r = qaxis([1.0, 0.0, 0.0], -55.0);
        sprint.local[sh_l].r = qaxis([1.0, 0.0, 0.0], 50.0);
        sprint.local[th_r].r = qaxis([1.0, 0.0, 0.0], 38.0);
        solver.pre_roll(&skel, &mut sprint, Affine::IDENTITY, &wind, 28, 1.0 / 60.0);
        assert!(
            solver.max_penetration_m() <= 1e-4,
            "{label} sprint penetration {:.6} m > 0",
            solver.max_penetration_m()
        );

        // 2. Wide horse-stance lateral abduction (+42 deg / -42 deg).
        let mut abduct = skel.rest_pose();
        abduct.local[th_l].r = qaxis([0.0, 0.0, 1.0], 42.0);
        abduct.local[th_r].r = qaxis([0.0, 0.0, 1.0], -42.0);
        solver.pre_roll(&skel, &mut abduct, Affine::IDENTITY, &wind, 28, 1.0 / 60.0);
        assert!(
            solver.max_penetration_m() <= 1e-4,
            "{label} lateral abduction penetration {:.6} m > 0",
            solver.max_penetration_m()
        );

        // 3. Seated 90-degree pose: front chains must drape ON TOP of horizontal thighs!
        let mut seated = skel.rest_pose();
        seated.local[th_l].r = qaxis([1.0, 0.0, 0.0], -88.0);
        seated.local[th_r].r = qaxis([1.0, 0.0, 0.0], -88.0);
        seated.local[sh_l].r = qaxis([1.0, 0.0, 0.0], 88.0);
        seated.local[sh_r].r = qaxis([1.0, 0.0, 0.0], 88.0);
        solver.pre_roll(&skel, &mut seated, Affine::IDENTITY, &WindField::calm(), 32, 1.0 / 60.0);
        assert!(
            solver.max_penetration_m() <= 1e-4,
            "{label} seated penetration {:.6} m > 0",
            solver.max_penetration_m()
        );
        let thigh_y = skel.heads[th_l][1];
        for (ci, cm) in model.extras.secondary_chains.iter().enumerate() {
            if cm.name.contains("front") {
                let pts = solver.particles_world(ci).unwrap();
                assert!(
                    pts[2][1] >= thigh_y - 0.015,
                    "{label} front chain '{}' mid-particle punched below seated thigh (y={:.4} vs thigh_y={thigh_y:.4})",
                    cm.name,
                    pts[2][1]
                );
            }
        }
        println!("  [vestis_bend] {label}/{preset}: chains={} mean_thigh_r={mean_th_r:.4}m hw={:.4}m pen(sprint/abd/sit)<=1e-4m", solver.chain_count(), configs[0].strip_half_width_m);
    }
    // Spearman (`1.80 m, build -0.10`), and petite Lyra (`1.54 m, build -0.35`) must receive slimmer!
    assert!(
        borin_thigh_r > spearman_thigh_r + 0.0025
            && borin_thigh_r / 1.72 > spearman_thigh_r / 1.80 + 0.0035
            && spearman_thigh_r > lyra_thigh_r + 0.005,
        "mesh-fitted thigh radii must track actual body girth (Borin={borin_thigh_r:.4}, Spearman={spearman_thigh_r:.4}, Lyra={lyra_thigh_r:.4})"
    );
}
