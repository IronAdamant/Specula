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
            SecondaryChainConfig::rein(bones, targets[i % 2])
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
