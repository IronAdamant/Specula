//! End-to-end Creation Engine 2 (Starfield) binary round-trip verification gate.
//!
//! Includes `src/test_reader.rs` strictly inside this integration test binary while keeping
//! `specula-ce2`'s public API 100% export-only.

#[path = "../src/test_reader.rs"]
mod test_reader;

use std::collections::{BTreeMap, BTreeSet};

use specula_asset_ir::{
    AlphaModeIR, AssetExporter, AssetIR, CodecErrorCode, CodecRegistry, CoordinateSystem,
    ExportOptions, FormatTolerance, GeometryIR, JointIR, MaterialSlotIR, MaterialSwapRef,
    MetaValue, RoundTripDiff, SkeletonIR, SkinWeightsIR, SocketIR, SubmeshIR, TextureColorSpace,
    TextureIR, TextureSemantic,
};
use specula_ce2::mesh_ce2::{SubmeshPartitionMode, CE2_MAX_VERTICES_PER_MESH};
use specula_ce2::mesh_pack::{CE2_MAX_MESHLET_TRIANGLES, CE2_MAX_MESHLET_VERTICES};
use specula_ce2::nif::{
    write_nif_scene, Fallout4NifCodec, NifGeometryInput, NifVersionCodec, SkyrimSeNifCodec,
    BETHESDA_LEGACY_UNIT_SCALE, FO4_BS_VERSION, SKYRIM_SE_BS_VERSION, STARFIELD_BS_VERSION,
};
use specula_ce2::{Ce2ExportConfig, StarfieldExporter};
use specula_core::dmath;
use specula_core::{toml, Json};

/// Builds a closed, outward-CCW, multi-material, skinned Starfield mech chassis fixture
/// with UV0/UV1, MikkTSpace tangents, RGBA vertex colors, bone hierarchy (`Bone_Chassis_Core` +
/// arms), `AP_*` sockets, and faction `.mat` swaps.
fn build_starfield_mech_fixture(eight_influences: bool) -> AssetIR {
    let mut ir = AssetIR::new("starborn_chassis_mk1");
    ir.coordinate_system = CoordinateSystem::RightHandedYUpMeters;

    // Build two disjoint closed unit boxes stacked vertically so submeshes 0 and 1 have
    // clean manifold outward-CCW topology, valid UVs, tangents, and normals.
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut tangents = Vec::new();
    let mut uv0 = Vec::new();
    let mut uv1 = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();

    let push_box = |cx: f32,
                    cy: f32,
                    cz: f32,
                    hx: f32,
                    hy: f32,
                    hz: f32,
                    positions: &mut Vec<[f32; 3]>,
                    normals: &mut Vec<[f32; 3]>,
                    tangents: &mut Vec<[f32; 4]>,
                    uv0: &mut Vec<[f32; 2]>,
                    uv1: &mut Vec<[f32; 2]>,
                    colors: &mut Vec<[f32; 4]>,
                    indices: &mut Vec<u32>|
     -> (u32, u32) {
        let first_index = indices.len() as u32;
        // 6 faces with outward CCW winding in right-handed +Y up space.
        type BoxFace = ([f32; 3], [f32; 4], [[f32; 3]; 4]);
        let faces: [BoxFace; 6] = [
            // +Z face
            (
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 0.0, 1.0],
                [
                    [cx - hx, cy - hy, cz + hz],
                    [cx + hx, cy - hy, cz + hz],
                    [cx + hx, cy + hy, cz + hz],
                    [cx - hx, cy + hy, cz + hz],
                ],
            ),
            // -Z face
            (
                [0.0, 0.0, -1.0],
                [-1.0, 0.0, 0.0, 1.0],
                [
                    [cx + hx, cy - hy, cz - hz],
                    [cx - hx, cy - hy, cz - hz],
                    [cx - hx, cy + hy, cz - hz],
                    [cx + hx, cy + hy, cz - hz],
                ],
            ),
            // +X face
            (
                [1.0, 0.0, 0.0],
                [0.0, 0.0, -1.0, 1.0],
                [
                    [cx + hx, cy - hy, cz + hz],
                    [cx + hx, cy - hy, cz - hz],
                    [cx + hx, cy + hy, cz - hz],
                    [cx + hx, cy + hy, cz + hz],
                ],
            ),
            // -X face
            (
                [-1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, -1.0],
                [
                    [cx - hx, cy - hy, cz - hz],
                    [cx - hx, cy - hy, cz + hz],
                    [cx - hx, cy + hy, cz + hz],
                    [cx - hx, cy + hy, cz - hz],
                ],
            ),
            // +Y face
            (
                [0.0, 1.0, 0.0],
                [1.0, 0.0, 0.0, 1.0],
                [
                    [cx - hx, cy + hy, cz + hz],
                    [cx + hx, cy + hy, cz + hz],
                    [cx + hx, cy + hy, cz - hz],
                    [cx - hx, cy + hy, cz - hz],
                ],
            ),
            // -Y face
            (
                [0.0, -1.0, 0.0],
                [1.0, 0.0, 0.0, -1.0],
                [
                    [cx - hx, cy - hy, cz - hz],
                    [cx + hx, cy - hy, cz - hz],
                    [cx + hx, cy - hy, cz + hz],
                    [cx - hx, cy - hy, cz + hz],
                ],
            ),
        ];
        let f_uv0 = [[0.05, 0.05], [0.95, 0.05], [0.95, 0.95], [0.05, 0.95]];
        let f_uv1 = [[0.1, 0.2], [0.8, 0.2], [0.8, 0.7], [0.1, 0.7]];
        for (fi, (n, t, verts)) in faces.into_iter().enumerate() {
            let base = positions.len() as u32;
            for vi in 0..4 {
                positions.push(verts[vi]);
                normals.push(n);
                tangents.push(t);
                uv0.push(f_uv0[vi]);
                uv1.push(f_uv1[vi]);
                let tint = (fi as f32 + 1.0) / 6.0;
                colors.push([tint, 0.5, 1.0 - tint * 0.5, 1.0]);
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        (first_index, indices.len() as u32 - first_index)
    };

    let (f0, c0) = push_box(
        0.0, 0.9, 0.0, 0.45, 0.55, 0.35, &mut positions, &mut normals, &mut tangents, &mut uv0,
        &mut uv1, &mut colors, &mut indices,
    );
    let (f1, c1) = push_box(
        0.0, 1.65, 0.05, 0.22, 0.18, 0.20, &mut positions, &mut normals, &mut tangents, &mut uv0,
        &mut uv1, &mut colors, &mut indices,
    );

    let vcount = positions.len();
    let skin = if eight_influences {
        let mut joints = Vec::with_capacity(vcount);
        let mut weights = Vec::with_capacity(vcount);
        for i in 0..vcount {
            if i < 24 {
                joints.push([0, 1, 2, 0, 0, 0, 0, 0]);
                weights.push([0.6, 0.25, 0.15, 0.0, 0.0, 0.0, 0.0, 0.0]);
            } else {
                joints.push([1, 0, 2, 0, 0, 0, 0, 0]);
                weights.push([0.7, 0.2, 0.1, 0.0, 0.0, 0.0, 0.0, 0.0]);
            }
        }
        Some(SkinWeightsIR::Eight { joints, weights })
    } else {
        let mut joints = Vec::with_capacity(vcount);
        let mut weights = Vec::with_capacity(vcount);
        for i in 0..vcount {
            if i < 24 {
                joints.push([0, 1, 0, 0]);
                weights.push([0.75, 0.25, 0.0, 0.0]);
            } else {
                joints.push([1, 2, 0, 0]);
                weights.push([0.8, 0.2, 0.0, 0.0]);
            }
        }
        Some(SkinWeightsIR::Four { joints, weights })
    };

    ir.geometry = GeometryIR {
        positions,
        normals,
        tangents,
        bitangents: Vec::new(),
        uv_channels: vec![uv0, uv1],
        colors,
        skin,
        indices,
        submeshes: vec![
            SubmeshIR {
                name: "chassis_armor".into(),
                material_index: 0,
                first_index: f0,
                index_count: c0,
                zone_bit: Some(0),
            },
            SubmeshIR {
                name: "helm_visor".into(),
                material_index: 1,
                first_index: f1,
                index_count: c1,
                zone_bit: Some(1),
            },
        ],
    };

    // Skeleton: Bone_Chassis_Core -> Bone_Torso_Upper -> Bone_Mount_Ring
    let identity_m = [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    let mut ibm1 = identity_m;
    ibm1[13] = -0.9;
    let mut ibm2 = identity_m;
    ibm2[13] = -1.45;
    ir.skeleton = Some(SkeletonIR {
        joints: vec![
            JointIR {
                name: "Bone_Chassis_Core".into(),
                parent: None,
                bind_translation: [0.0, 0.0, 0.0],
                bind_rotation: [0.0, 0.0, 0.0, 1.0],
                bind_scale: [1.0, 1.0, 1.0],
                inverse_bind_matrix: identity_m,
                tail_hint: Some([0.0, 0.9, 0.0]),
            },
            JointIR {
                name: "Bone_Torso_Upper".into(),
                parent: Some(0),
                bind_translation: [0.0, 0.9, 0.0],
                bind_rotation: [0.0, 0.0, 0.0, 1.0],
                bind_scale: [1.0, 1.0, 1.0],
                inverse_bind_matrix: ibm1,
                tail_hint: Some([0.0, 1.45, 0.0]),
            },
            JointIR {
                name: "Bone_Mount_Ring".into(),
                parent: Some(1),
                bind_translation: [0.0, 0.55, 0.0],
                bind_rotation: [0.0, 0.0, 0.0, 1.0],
                bind_scale: [1.0, 1.0, 1.0],
                inverse_bind_matrix: ibm2,
                tail_hint: Some([0.0, 1.75, 0.0]),
            },
        ],
    });

    // Non-trivial rotations for sockets to stress-test +Y -> +Z -> +Y matrix conversion!
    let quat_y = |deg: f32| -> [f32; 4] {
        let (s, c) = dmath::sin_cos(deg.to_radians() * 0.5);
        [0.0, s, 0.0, c]
    };
    let quat_xyz = |ax: f32, ay: f32, az: f32, deg: f32| -> [f32; 4] {
        let len = (ax * ax + ay * ay + az * az).sqrt();
        let (s, c) = dmath::sin_cos(deg.to_radians() * 0.5);
        [ax / len * s, ay / len * s, az / len * s, c]
    };

    ir.sockets = vec![
        SocketIR {
            name: "AP_DORSAL_PACK".into(),
            parent_joint: Some("Bone_Torso_Upper".into()),
            position: [0.0, 0.15, -0.45],
            rotation: quat_y(180.0),
            scale: [1.0, 1.0, 1.0],
            radius_m: 0.05,
            sweep_envelope: None,
            tags: BTreeMap::from([("slot".into(), "pack".into())]),
        },
        SocketIR {
            name: "AP_WEAPON_L".into(),
            parent_joint: Some("Bone_Torso_Upper".into()),
            position: [-0.55, 0.12, 0.10],
            rotation: quat_xyz(0.2, 0.9, 0.3, 35.0),
            scale: [1.0, 1.0, 1.0],
            radius_m: 0.04,
            sweep_envelope: None,
            tags: BTreeMap::from([("side".into(), "left".into())]),
        },
        SocketIR {
            name: "AP_WEAPON_R".into(),
            parent_joint: Some("Bone_Torso_Upper".into()),
            position: [0.55, 0.12, 0.10],
            rotation: quat_xyz(0.2, -0.9, -0.3, 35.0),
            scale: [1.0, 1.0, 1.0],
            radius_m: 0.04,
            sweep_envelope: None,
            tags: BTreeMap::from([("side".into(), "right".into())]),
        },
        SocketIR {
            name: "AP_STARBORN_SOCKET".into(),
            parent_joint: Some("Bone_Mount_Ring".into()),
            position: [0.0, 0.44, 0.02],
            rotation: quat_xyz(0.6, 0.4, -0.7, 52.5),
            scale: [1.0, 1.0, 1.0],
            radius_m: 0.03,
            sweep_envelope: None,
            tags: BTreeMap::from([("faction".into(), "starborn".into())]),
        },
    ];

    // Textures & Materials + Faction Swaps
    ir.textures = vec![
        TextureIR {
            name: "chassis_albedo".into(),
            width: 4,
            height: 4,
            color_space: TextureColorSpace::Srgb,
            semantic: TextureSemantic::BaseColor,
            rgba8: vec![200; 64],
            uri: None,
        },
        TextureIR {
            name: "chassis_nrm".into(),
            width: 4,
            height: 4,
            color_space: TextureColorSpace::Linear,
            semantic: TextureSemantic::Normal,
            rgba8: vec![128; 64],
            uri: None,
        },
        TextureIR {
            name: "chassis_mr".into(),
            width: 4,
            height: 4,
            color_space: TextureColorSpace::Linear,
            semantic: TextureSemantic::MetallicRoughness,
            rgba8: vec![128; 64],
            uri: None,
        },
        TextureIR {
            name: "chassis_ao".into(),
            width: 4,
            height: 4,
            color_space: TextureColorSpace::Linear,
            semantic: TextureSemantic::Occlusion,
            rgba8: vec![255; 64],
            uri: None,
        },
        TextureIR {
            name: "visor_emissive".into(),
            width: 4,
            height: 4,
            color_space: TextureColorSpace::Srgb,
            semantic: TextureSemantic::Emissive,
            rgba8: vec![255; 64],
            uri: None,
        },
    ];

    let mut armor_swaps = BTreeMap::new();
    armor_swaps.insert(
        "uc_sysdef".into(),
        MaterialSwapRef {
            target_material: "chassis_uc_sysdef".into(),
            label: Some("UC SysDef".into()),
            tags: BTreeMap::from([("faction".into(), "uc".into())]),
        },
    );
    armor_swaps.insert(
        "crimson_fleet".into(),
        MaterialSwapRef {
            target_material: "chassis_crimson_fleet".into(),
            label: Some("Crimson Fleet".into()),
            tags: BTreeMap::from([("faction".into(), "crimson_fleet".into())]),
        },
    );

    ir.materials = vec![
        MaterialSlotIR {
            name: "chassis_armor".into(),
            base_color_factor: [0.65, 0.68, 0.72, 1.0],
            metallic_factor: 0.85,
            roughness_factor: 0.35,
            emissive_factor: [0.0, 0.0, 0.0],
            emissive_strength: 0.0,
            specular_factor: 0.55,
            alpha_mode: AlphaModeIR::Opaque,
            double_sided: false,
            base_color_texture: Some(0),
            normal_texture: Some(1),
            metallic_roughness_texture: Some(2),
            occlusion_texture: Some(3),
            emissive_texture: None,
            material_swaps: armor_swaps,
            extra: BTreeMap::new(),
        },
        MaterialSlotIR {
            name: "helm_visor".into(),
            base_color_factor: [0.1, 0.4, 0.9, 0.85],
            metallic_factor: 0.2,
            roughness_factor: 0.12,
            emissive_factor: [0.2, 0.6, 1.0],
            emissive_strength: 3.0,
            specular_factor: 0.8,
            alpha_mode: AlphaModeIR::Blend,
            double_sided: true,
            base_color_texture: Some(0),
            normal_texture: Some(1),
            metallic_roughness_texture: Some(2),
            occlusion_texture: None,
            emissive_texture: Some(4),
            material_swaps: BTreeMap::new(),
            extra: BTreeMap::new(),
        },
    ];

    ir.canonicalize();
    ir
}

#[test]
fn ce2_full_binary_roundtrip_and_determinism_gate() {
    let source = build_starfield_mech_fixture(false);
    let exporter = StarfieldExporter::new();

    // Verify public exporter capabilities are strictly export-only.
    let caps = exporter.capabilities();
    assert_eq!(caps.format_id, "starfield_ce2");
    assert!(caps.supports_export);
    assert!(!caps.supports_import, "specula-ce2 must be publicly export-only");
    assert_eq!(caps.max_vertices_per_submesh, Some(CE2_MAX_VERTICES_PER_MESH as u32));

    let mut reg = CodecRegistry::new();
    reg.register_exporter(Box::new(StarfieldExporter::new())).expect("register exporter");

    let opts = ExportOptions::default();
    let artifact_a = reg.export_checked("starfield_ce2", &source, &opts).expect("export run 1");
    let artifact_b = reg.export_checked("starfield_ce2", &source, &opts).expect("export run 2");

    // 1. Bit-identical byte determinism across 2 runs!
    assert_eq!(artifact_a.primary_bytes, artifact_b.primary_bytes, "NIF bytes must be deterministic");
    assert_eq!(artifact_a.sidecars, artifact_b.sidecars, "all sidecars must be bit-identical");

    // 2. Parse emitted `.nif`, `.mesh`, and `.mat` bytes back into `AssetIR'`.
    let parsed = test_reader::parse_ce2_artifact(&artifact_a).expect("parse emitted CE2 bundle");
    assert_eq!(parsed.nif.bs_version, STARFIELD_BS_VERSION);
    assert_eq!(parsed.nif.roots, vec![0]);
    assert_eq!(parsed.nif.geometries.len(), 2, "2 submeshes -> 2 BSGeometry nodes");
    assert_eq!(parsed.nif.connect_points.len(), 4, "4 AP_* connect points");

    // Verify exact vertex/triangle counts and meshlet coverage/limits.
    let mesh = parsed.meshes.values().next().expect("at least one .mesh");
    assert!(mesh.geometry_specula.vertex_count() < CE2_MAX_VERTICES_PER_MESH);
    assert_eq!(mesh.geometry_specula.vertex_count(), source.geometry.vertex_count());
    assert_eq!(mesh.geometry_specula.triangle_count(), source.geometry.triangle_count());
    assert!(!mesh.meshlets.is_empty());

    let mut covered_tris = 0usize;
    let mut covered_tri_tuples: BTreeSet<[u32; 3]> = BTreeSet::new();
    for m in &mesh.meshlets {
        assert!(
            (m.vertex_count as usize) <= CE2_MAX_MESHLET_VERTICES && m.vertex_count > 0,
            "meshlet vertex count {} out of 1..={CE2_MAX_MESHLET_VERTICES}",
            m.vertex_count
        );
        assert!(
            (m.primitive_count as usize) <= CE2_MAX_MESHLET_TRIANGLES && m.primitive_count > 0,
            "meshlet primitive count {} out of 1..={CE2_MAX_MESHLET_TRIANGLES}",
            m.primitive_count
        );
        assert!(m.sphere_radius.is_finite() && m.sphere_radius > 0.0);
        assert!(m.cone_cutoff.is_finite() && (-1.0..=1.0).contains(&m.cone_cutoff));

        let vslice = &mesh.meshlet_vertex_indices
            [m.vertex_offset as usize..(m.vertex_offset + m.vertex_count) as usize];
        let pslice = &mesh.meshlet_primitive_indices
            [m.primitive_offset as usize..(m.primitive_offset + m.primitive_count) as usize];
        for &[a, b, c] in pslice {
            let tri = [
                u32::from(vslice[a as usize]),
                u32::from(vslice[b as usize]),
                u32::from(vslice[c as usize]),
            ];
            covered_tri_tuples.insert(tri);
            covered_tris += 1;
        }
    }
    assert_eq!(covered_tris, source.geometry.triangle_count(), "meshlets must cover every triangle exactly once");
    for &tri in source.geometry.indices.as_chunks::<3>().0 {
        assert!(
            covered_tri_tuples.contains(&tri),
            "source triangle {tri:?} missing from meshlets"
        );
    }

    // 3. RoundTripDiff strict numeric verification:
    //    - AABB drift <= 5e-4 m
    //    - Normal drift <= 0.5 deg
    //    - UV drift <= 5e-4
    //    - AP_* socket pos drift <= 1e-4 m (0.1 mm) & rot drift <= 0.05 deg
    let tol = FormatTolerance {
        max_vertex_count_delta: 0,
        max_triangle_count_delta: 0,
        max_aabb_drift_m: 5e-4,
        max_position_drift_m: 5e-4,
        max_normal_angle_deg: 0.5,
        max_uv_drift: 5e-4,
        max_socket_pos_drift_mm: 0.1, // 1e-4 m
        max_socket_rot_drift_deg: 0.05,
        max_skin_weight_sum_drift: 1e-3,
        require_exact_submesh_count: true,
        require_exact_socket_names: true,
    };
    let diff = RoundTripDiff::compare(&source, &parsed.reconstructed, &tol);
    assert!(diff.passed, "CE2 round-trip diff failed: {:#?}", diff);

    // 4. Verify tangent handedness sign preserved across +Y -> +Z -> +Y.
    assert_eq!(parsed.reconstructed.geometry.tangents.len(), source.geometry.tangents.len());
    for (st, dt) in source.geometry.tangents.iter().zip(&parsed.reconstructed.geometry.tangents) {
        assert_eq!(st[3].signum(), dt[3].signum(), "tangent handedness flipped");
    }

    // 4b. Verify skeleton hierarchy (`Bone_Chassis_Core` + children) and inverse-bind matrices round-trip.
    let src_skel = source.skeleton.as_ref().expect("source skeleton");
    let dst_skel = parsed.reconstructed.skeleton.as_ref().expect("reconstructed skeleton");
    assert_eq!(dst_skel.joints.len(), src_skel.joints.len());
    for (sj, dj) in src_skel.joints.iter().zip(&dst_skel.joints) {
        assert_eq!(sj.name, dj.name);
        assert_eq!(sj.parent, dj.parent);
        for k in 0..3 {
            assert!((sj.bind_translation[k] - dj.bind_translation[k]).abs() < 1e-5);
        }
        for k in 0..16 {
            assert!(
                (sj.inverse_bind_matrix[k] - dj.inverse_bind_matrix[k]).abs() < 1e-5,
                "IBM[{k}] drift for {}",
                sj.name
            );
        }
    }

    // 5. Verify base + faction swap `.mat` sidecars preserved completely.
    assert_eq!(parsed.materials.len(), 4, "2 base mats + 2 faction swap mats");
    let armor_mat = parsed
        .reconstructed
        .materials
        .iter()
        .find(|m| m.name == "chassis_armor")
        .expect("reconstructed chassis_armor material");
    assert_eq!(armor_mat.material_swaps.len(), 2);
    assert!(armor_mat.material_swaps.contains_key("uc_sysdef"));
    assert!(armor_mat.material_swaps.contains_key("crimson_fleet"));

    // 6. Verify `specula.mod_manifest.v1` JSON & TOML sidecars parse cleanly and carry OMOD/COBJ/KYWD hints.
    let manifest_json_bytes = artifact_a
        .sidecars
        .get("manifests/starborn_chassis_mk1.manifest.json")
        .expect("manifest JSON sidecar");
    let manifest_json = Json::parse(std::str::from_utf8(manifest_json_bytes).unwrap()).expect("parse manifest JSON");
    assert_eq!(manifest_json.get("schema").and_then(Json::as_str), Some("specula.mod_manifest.v1"));
    let hints = manifest_json.get("record_hints").expect("record_hints");
    assert_eq!(hints.get("bs_version").and_then(Json::as_i64), Some(172));
    assert_eq!(
        hints.get("omod_material_swaps").and_then(Json::as_array).map(|a| a.len()),
        Some(2)
    );
    assert_eq!(
        hints.get("cobj_recipes").and_then(Json::as_array).map(|a| a.len()),
        Some(2)
    );
    assert_eq!(
        hints.get("kywd_attach_points").and_then(Json::as_array).map(|a| a.len()),
        Some(4)
    );

    let manifest_toml_bytes = artifact_a
        .sidecars
        .get("manifests/starborn_chassis_mk1.manifest.toml")
        .expect("manifest TOML sidecar");
    let toml_text = std::str::from_utf8(manifest_toml_bytes).unwrap();
    let parsed_toml = toml::parse(toml_text).expect("valid TOML 1.0 manifest");
    assert!(parsed_toml.get("schema").is_some());
}

#[test]
fn ce2_eight_influence_skinning_roundtrips_cleanly() {
    let source = build_starfield_mech_fixture(true);
    let exporter = StarfieldExporter::new();
    let artifact = exporter.export(&source, &ExportOptions::default()).expect("export 8-influence");
    let parsed = test_reader::parse_ce2_artifact(&artifact).expect("parse 8-influence");

    match &parsed.reconstructed.geometry.skin {
        Some(SkinWeightsIR::Eight { joints, weights }) => {
            assert_eq!(joints.len(), source.geometry.vertex_count());
            assert_eq!(weights.len(), source.geometry.vertex_count());
        }
        other => panic!("expected 8-influence skinning, got {other:?}"),
    }
    let diff = RoundTripDiff::compare(&source, &parsed.reconstructed, &FormatTolerance::quantized());
    assert!(diff.passed, "8-influence diff failed: {:#?}", diff);
}

#[test]
fn ce2_rejects_over_65535_vertices_and_supports_deterministic_partitioning() {
    // Build a valid open triangle strip grid with 65,536 vertices (exceeding 65,535 by 1!).
    let cols = 256usize;
    let rows = 256usize; // 256 * 256 = 65,536 vertices
    let mut positions = Vec::with_capacity(cols * rows);
    let mut normals = Vec::with_capacity(cols * rows);
    let mut uv0 = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            let x = (c as f32) * 0.01;
            let z = (r as f32) * 0.01;
            positions.push([x, 0.0, z]);
            normals.push([0.0, 1.0, 0.0]);
            uv0.push([c as f32 / (cols - 1) as f32, r as f32 / (rows - 1) as f32]);
        }
    }
    let mut indices = Vec::new();
    for r in 0..(rows - 1) {
        for c in 0..(cols - 1) {
            let i00 = (r * cols + c) as u32;
            let i10 = i00 + 1;
            let i01 = i00 + cols as u32;
            let i11 = i01 + 1;
            indices.extend_from_slice(&[i00, i01, i10, i10, i01, i11]);
        }
    }
    let mut ir = AssetIR::new("oversized_terrain_patch");
    ir.geometry = GeometryIR {
        positions,
        normals,
        tangents: Vec::new(),
        bitangents: Vec::new(),
        uv_channels: vec![uv0],
        colors: Vec::new(),
        skin: None,
        indices,
        submeshes: vec![SubmeshIR {
            name: "patch".into(),
            material_index: 0,
            first_index: 0,
            index_count: ((rows - 1) * (cols - 1) * 6) as u32,
            zone_bit: None,
        }],
    };
    ir.materials.push(MaterialSlotIR { name: "ground".into(), ..MaterialSlotIR::default() });

    // Default Reject mode MUST fail with CodecErrorCode::LimitExceeded.
    let exporter = StarfieldExporter::new();
    let err = exporter.export(&ir, &ExportOptions::default()).expect_err("must reject > 65535 verts");
    assert_eq!(err.code, CodecErrorCode::LimitExceeded, "unexpected error: {err}");

    // Opt-in deterministic Partition mode splits cleanly into >= 2 `.mesh` files each <= 65,535 verts.
    let mut part_opts = ExportOptions::default();
    part_opts
        .extra
        .insert("ce2.partition_oversized_mesh".into(), MetaValue::Bool(true));
    let part_exporter = StarfieldExporter::with_config(Ce2ExportConfig {
        partition_mode: SubmeshPartitionMode::Partition,
        ..Ce2ExportConfig::default()
    });
    let artifact = part_exporter.export(&ir, &part_opts).expect("partitioned export");
    let mesh_sidecars: Vec<(&String, &Vec<u8>)> =
        artifact.sidecars.iter().filter(|(k, _)| k.ends_with(".mesh")).collect();
    assert!(mesh_sidecars.len() >= 2, "expected >= 2 partitioned .mesh files");

    let mut total_tris = 0usize;
    for (path, bytes) in mesh_sidecars {
        let pm = test_reader::parse_ce2_mesh(bytes).expect("parse partitioned mesh");
        assert!(
            pm.geometry_specula.vertex_count() <= CE2_MAX_VERTICES_PER_MESH,
            "{path} exceeded cap"
        );
        total_tris += pm.geometry_specula.triangle_count();
    }
    assert_eq!(total_tris, ir.geometry.triangle_count());
}

#[test]
fn ce2_prewrite_audit_rejects_degenerate_and_non_finite_geometry() {
    let exporter = StarfieldExporter::new();

    // Non-finite vertex coordinate
    let mut bad_nan = build_starfield_mech_fixture(false);
    bad_nan.geometry.positions[0][1] = f32::NAN;
    let err = exporter.export(&bad_nan, &ExportOptions::default()).expect_err("must reject NaN");
    assert_eq!(err.code, CodecErrorCode::ValidationFailed);

    // Degenerate zero-area triangle
    let mut bad_degen = build_starfield_mech_fixture(false);
    bad_degen.geometry.positions[1] = bad_degen.geometry.positions[0];
    let err = exporter
        .export(&bad_degen, &ExportOptions::default())
        .expect_err("must reject degenerate triangle");
    assert_eq!(err.code, CodecErrorCode::ValidationFailed);

    // Winding conflict (flip one triangle on a shared manifold edge)
    let mut bad_winding = build_starfield_mech_fixture(false);
    bad_winding.geometry.indices.swap(1, 2);
    let err = exporter
        .export(&bad_winding, &ExportOptions::default())
        .expect_err("must reject conflicting triangle winding");
    assert_eq!(err.code, CodecErrorCode::ValidationFailed);
}

#[test]
fn ce2_multi_meshlet_spatial_subdivision_covers_all_triangles_within_limits() {
    // 14x14 grid = 196 verts, 338 triangles -> forces >= 4 spatial meshlets (max 64 verts / 126 tris).
    let cols = 14usize;
    let rows = 14usize;
    let mut positions = Vec::with_capacity(cols * rows);
    let mut normals = Vec::with_capacity(cols * rows);
    let mut uv0 = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            let x = (c as f32) * 0.1;
            let z = (r as f32) * 0.1;
            let y = 0.05 * dmath::sin(x) * dmath::cos(z);
            positions.push([x, y, z]);
            normals.push([0.0, 1.0, 0.0]);
            uv0.push([c as f32 / (cols - 1) as f32, r as f32 / (rows - 1) as f32]);
        }
    }
    let mut indices = Vec::new();
    for r in 0..(rows - 1) {
        for c in 0..(cols - 1) {
            let i00 = (r * cols + c) as u32;
            let i10 = i00 + 1;
            let i01 = i00 + cols as u32;
            let i11 = i01 + 1;
            indices.extend_from_slice(&[i00, i01, i10, i10, i01, i11]);
        }
    }
    let mut ir = AssetIR::new("multi_meshlet_panel");
    ir.geometry = GeometryIR {
        positions,
        normals,
        tangents: Vec::new(),
        bitangents: Vec::new(),
        uv_channels: vec![uv0],
        colors: Vec::new(),
        skin: None,
        indices,
        submeshes: vec![SubmeshIR {
            name: "panel".into(),
            material_index: 0,
            first_index: 0,
            index_count: ((rows - 1) * (cols - 1) * 6) as u32,
            zone_bit: None,
        }],
    };
    ir.materials.push(MaterialSlotIR { name: "alloy".into(), ..MaterialSlotIR::default() });

    let artifact = StarfieldExporter::new()
        .export(&ir, &ExportOptions::default())
        .expect("export multi-meshlet panel");
    let parsed = test_reader::parse_ce2_artifact(&artifact).expect("parse panel");
    let mesh = parsed.meshes.values().next().expect("mesh");
    assert!(mesh.meshlets.len() >= 4, "expected >= 4 meshlets, got {}", mesh.meshlets.len());

    let mut total_prims = 0usize;
    let mut unique_tris = BTreeSet::new();
    for m in &mesh.meshlets {
        assert!(m.vertex_count as usize <= CE2_MAX_MESHLET_VERTICES);
        assert!(m.primitive_count as usize <= CE2_MAX_MESHLET_TRIANGLES);
        assert!(m.sphere_radius > 0.0 && m.sphere_radius.is_finite());
        assert!(m.cone_cutoff > 0.8, "gently curved panel should have tight normal cone: {}", m.cone_cutoff);
        let vs = &mesh.meshlet_vertex_indices
            [m.vertex_offset as usize..(m.vertex_offset + m.vertex_count) as usize];
        let ps = &mesh.meshlet_primitive_indices
            [m.primitive_offset as usize..(m.primitive_offset + m.primitive_count) as usize];
        for &[a, b, c] in ps {
            unique_tris.insert([u32::from(vs[a as usize]), u32::from(vs[b as usize]), u32::from(vs[c as usize])]);
            total_prims += 1;
        }
    }
    assert_eq!(total_prims, ir.geometry.triangle_count());
    assert_eq!(unique_tris.len(), ir.geometry.triangle_count());
}

#[test]
fn sibling_nif_codecs_fo4_and_skyrim_se_share_scene_builder_with_zero_ir_changes() {
    let source = build_starfield_mech_fixture(false);
    let geom_input = vec![NifGeometryInput {
        node_name: "chassis_armor".into(),
        submesh_index: 0,
        first_index: source.geometry.submeshes[0].first_index,
        index_count: source.geometry.submeshes[0].index_count,
        material_slot_index: 0,
        material_path: "materials/starborn_chassis_mk1/chassis_armor.bgsm".into(),
        bounding_sphere: [0.0, 0.0, 0.9, 0.8],
        geometry: &source.geometry,
        lod_meshes: Vec::new(),
    }];

    // Fallout 4: BSVersion 130, 69.99125 units/m, embedded BSTriShape + .bgsm
    let fo4_codec = Fallout4NifCodec;
    assert_eq!(fo4_codec.unit_scale(), BETHESDA_LEGACY_UNIT_SCALE);
    let fo4_nif = write_nif_scene(&source, &geom_input, &fo4_codec).expect("FO4 NIF");
    let parsed_fo4 = test_reader::parse_nif(&fo4_nif.bytes).expect("parse FO4 NIF");
    assert_eq!(parsed_fo4.bs_version, FO4_BS_VERSION);
    assert!(parsed_fo4.block_types.iter().any(|t| t == "BSTriShape"));
    assert!(parsed_fo4.strings.iter().any(|s| s.ends_with(".bgsm")));
    // Verify legacy Bethesda unit scale applied to socket translations (AP_DORSAL_PACK).
    let fo4_cp = parsed_fo4
        .connect_points
        .iter()
        .find(|c| c.name == "AP_DORSAL_PACK")
        .expect("FO4 AP_DORSAL_PACK");
    // Specula [0.0, 0.15, -0.45] -> CE2 [0.0, +0.45, +0.15] * 69.99125
    assert!((fo4_cp.translation_ce2[1] - 0.45 * BETHESDA_LEGACY_UNIT_SCALE).abs() < 1e-2);
    assert!((fo4_cp.translation_ce2[2] - 0.15 * BETHESDA_LEGACY_UNIT_SCALE).abs() < 1e-2);

    // Skyrim SE: BSVersion 100, 69.99125 units/m, embedded BSTriShape + BSLightingShaderProperty
    let sse_codec = SkyrimSeNifCodec;
    assert_eq!(sse_codec.unit_scale(), BETHESDA_LEGACY_UNIT_SCALE);
    let sse_nif = write_nif_scene(&source, &geom_input, &sse_codec).expect("Skyrim SE NIF");
    let parsed_sse = test_reader::parse_nif(&sse_nif.bytes).expect("parse Skyrim SE NIF");
    assert_eq!(parsed_sse.bs_version, SKYRIM_SE_BS_VERSION);
    assert!(parsed_sse.block_types.iter().any(|t| t == "BSTriShape"));
    assert!(parsed_sse.block_types.iter().any(|t| t == "BSLightingShaderProperty"));
}

#[test]
fn ce2_adversarial_collisions_f16_neg_zero_bounds_multipart_lod_and_reader_caps() {
    use specula_ce2::mat::export_materials;
    use specula_ce2::mesh_ce2::encode_ce2_meshes;
    use specula_ce2::mesh_pack::f32_to_f16;

    // 1. f32_to_f16 subnormal negative underflow (mant_rounded == 0) must return +0.0 (0x0000), not 0x8000.
    // -2^-25 = -2.9802322e-8 has unbiased = -25, mant = 0, round_up = false => mant_rounded == 0.
    assert_eq!(f32_to_f16(-2.980_232_2e-8), 0x0000);
    assert_eq!(f32_to_f16(-1e-8), 0x0000);

    // 2. Material sidecar path collision resistance: armor / armor_1 / armor + Crimson-Fleet / crimson_fleet.
    let mut ir = build_starfield_mech_fixture(false);
    let mut swaps = BTreeMap::new();
    swaps.insert(
        "Crimson-Fleet".to_owned(),
        MaterialSwapRef {
            target_material: "hull_cf_dash".into(),
            label: None,
            tags: BTreeMap::new(),
        },
    );
    swaps.insert(
        "crimson_fleet".to_owned(),
        MaterialSwapRef {
            target_material: "hull_cf_under".into(),
            label: None,
            tags: BTreeMap::new(),
        },
    );
    ir.materials = vec![
        MaterialSlotIR { name: "armor".into(), material_swaps: swaps, ..MaterialSlotIR::default() },
        MaterialSlotIR { name: "armor_1".into(), ..MaterialSlotIR::default() },
        MaterialSlotIR { name: "armor".into(), ..MaterialSlotIR::default() },
    ];
    let mat_set = export_materials(&ir).expect("collision-free material export");
    let unique_paths: BTreeSet<&str> = mat_set.artifacts.iter().map(|a| a.sidecar_path.as_str()).collect();
    assert_eq!(unique_paths.len(), 5, "3 bases + 2 swaps must all have distinct paths: {unique_paths:?}");
    let exported = StarfieldExporter::new()
        .export(&ir, &ExportOptions::default())
        .expect("full CE2 export with colliding names");
    for a in &mat_set.artifacts {
        assert!(exported.sidecars.contains_key(&a.sidecar_path), "missing sidecar {}", a.sidecar_path);
    }

    // 3. encode_single_mesh enforces UV channel length == vcount and checked submesh ranges.
    let mut bad_uv = build_starfield_mech_fixture(false);
    bad_uv.geometry.uv_channels[0].pop();
    assert_eq!(
        encode_ce2_meshes(&bad_uv.geometry, bad_uv.coordinate_system, SubmeshPartitionMode::Reject)
            .unwrap_err()
            .code,
        CodecErrorCode::ValidationFailed
    );

    let mut bad_sub = build_starfield_mech_fixture(false);
    bad_sub.geometry.submeshes[0].first_index = u32::MAX;
    bad_sub.geometry.submeshes[0].index_count = 3;
    assert_eq!(
        encode_ce2_meshes(&bad_sub.geometry, bad_sub.coordinate_system, SubmeshPartitionMode::Reject)
            .unwrap_err()
            .code,
        CodecErrorCode::InvalidData
    );

    // 4. Fallout4 BSTriShape checks submesh bounds & index overflow.
    let bad_geom_input = vec![NifGeometryInput {
        node_name: "bad".into(),
        submesh_index: 0,
        first_index: u32::MAX,
        index_count: 3,
        material_slot_index: 0,
        material_path: "materials/x/m.bgsm".into(),
        bounding_sphere: [0.0, 0.0, 0.0, 1.0],
        geometry: &ir.geometry,
        lod_meshes: Vec::new(),
    }];
    assert_eq!(
        write_nif_scene(&ir, &bad_geom_input, &Fallout4NifCodec).unwrap_err().code,
        CodecErrorCode::InvalidData
    );

    // 5. Multi-part LOD (> 65,535 vertices under Partition mode) must be explicitly rejected, not silently dropped.
    let mut big_lod = GeometryIR::default();
    let tri_count = (CE2_MAX_VERTICES_PER_MESH / 3) + 10;
    big_lod.positions.reserve(tri_count * 3);
    big_lod.indices.reserve(tri_count * 3);
    for t in 0..tri_count {
        let x = (t % 256) as f32 * 0.01;
        let y = (t / 256) as f32 * 0.01;
        let b = (t * 3) as u32;
        big_lod.positions.push([x, y, 0.0]);
        big_lod.positions.push([x + 0.005, y, 0.0]);
        big_lod.positions.push([x, y + 0.005, 0.0]);
        big_lod.indices.extend_from_slice(&[b, b + 1, b + 2]);
    }
    let mut lod_asset = build_starfield_mech_fixture(false);
    lod_asset.lods.push(big_lod);
    let part_exporter = StarfieldExporter::with_config(Ce2ExportConfig {
        partition_mode: SubmeshPartitionMode::Partition,
        ..Ce2ExportConfig::default()
    });
    assert_eq!(
        part_exporter.export(&lod_asset, &ExportOptions::default()).unwrap_err().code,
        CodecErrorCode::LimitExceeded
    );

    // 6. test_reader bounds Vec::with_capacity by r.remaining() / min_elem_bytes (zero OOM on hostile headers).
    let mut hostile_mesh = Vec::new();
    hostile_mesh.extend_from_slice(b"CE2M");
    hostile_mesh.extend_from_slice(&2u32.to_le_bytes()); // version
    hostile_mesh.extend_from_slice(&7u32.to_le_bytes()); // flags
    hostile_mesh.extend_from_slice(&u32::MAX.to_le_bytes()); // vcount
    hostile_mesh.extend_from_slice(&u32::MAX.to_le_bytes()); // icount
    hostile_mesh.extend_from_slice(&u32::MAX.to_le_bytes()); // scount
    hostile_mesh.extend_from_slice(&u32::MAX.to_le_bytes()); // mcount
    hostile_mesh.extend_from_slice(&u32::MAX.to_le_bytes()); // mvcount
    hostile_mesh.extend_from_slice(&u32::MAX.to_le_bytes()); // mpcount
    hostile_mesh.extend_from_slice(&[2, 4, 0, 0]);
    hostile_mesh.extend_from_slice(&[0u8; 16 * 4]); // bounds floats
    assert!(test_reader::parse_ce2_mesh(&hostile_mesh).is_err());

    let mut hostile_nif = Vec::new();
    hostile_nif.extend_from_slice(b"Gamebryo File Format, Version 20.2.0.7\n");
    hostile_nif.extend_from_slice(&0x1402_0007u32.to_le_bytes());
    hostile_nif.push(1);
    hostile_nif.extend_from_slice(&12u32.to_le_bytes());
    hostile_nif.extend_from_slice(&u32::MAX.to_le_bytes()); // num_blocks
    hostile_nif.extend_from_slice(&172u32.to_le_bytes());
    hostile_nif.extend_from_slice(&[0, 0, 0]); // empty short strings
    hostile_nif.extend_from_slice(&u16::MAX.to_le_bytes()); // num_block_types
    assert!(test_reader::parse_nif(&hostile_nif).is_err());
}
