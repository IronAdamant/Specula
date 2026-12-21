use std::collections::BTreeMap;

use specula_anim::math as amath;
use specula_asset_ir::*;
use specula_gltf::{GlbCodec, GltfCodec};
use specula_interchange::{
    detect_stl_format, register_interchange_codecs, ObjCodec, StlAsciiCodec, StlBinaryCodec,
    StlCodec, StlFormat,
};

fn build_parametric_socketed_asset(eight_influences: bool) -> AssetIR {
    type FaceSpec = ([f32; 3], [f32; 4], [[f32; 3]; 4]);
    let faces: [FaceSpec; 6] = [
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 1.0], [[-0.5, 0.0, 0.5], [0.5, 0.0, 0.5], [0.5, 1.0, 0.5], [-0.5, 1.0, 0.5]]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0, 1.0], [[0.5, 0.0, -0.5], [-0.5, 0.0, -0.5], [-0.5, 1.0, -0.5], [0.5, 1.0, -0.5]]),
        ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0, 1.0], [[0.5, 0.0, 0.5], [0.5, 0.0, -0.5], [0.5, 1.0, -0.5], [0.5, 1.0, 0.5]]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 1.0], [[-0.5, 0.0, -0.5], [-0.5, 0.0, 0.5], [-0.5, 1.0, 0.5], [-0.5, 1.0, -0.5]]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0, 1.0], [[-0.5, 1.0, 0.5], [0.5, 1.0, 0.5], [0.5, 1.0, -0.5], [-0.5, 1.0, -0.5]]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0, 1.0], [[-0.5, 0.0, -0.5], [0.5, 0.0, -0.5], [0.5, 0.0, 0.5], [-0.5, 0.0, 0.5]]),
    ];

    let mut positions = Vec::with_capacity(24);
    let mut normals = Vec::with_capacity(24);
    let mut tangents = Vec::with_capacity(24);
    let mut uv0 = Vec::with_capacity(24);
    let mut uv1 = Vec::with_capacity(24);
    let mut colors = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);

    for (fi, (n, t, verts)) in faces.iter().enumerate() {
        let base = (fi * 4) as u32;
        let u0 = (fi % 3) as f32 * 0.3 + 0.02;
        let v0 = (fi / 3) as f32 * 0.45 + 0.02;
        let f_uv0 = [[u0, v0], [u0 + 0.25, v0], [u0 + 0.25, v0 + 0.25], [u0, v0 + 0.25]];
        let f_uv1 = [[0.1, 0.1], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]];
        for k in 0..4 {
            positions.push(verts[k]);
            normals.push(*n);
            tangents.push(*t);
            uv0.push(f_uv0[k]);
            uv1.push(f_uv1[k]);
            colors.push([0.8, 0.6, 0.4, 1.0]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    let skin = if eight_influences {
        SkinWeightsIR::Eight {
            joints: vec![[0, 1, 0, 1, 0, 1, 0, 1]; 24],
            weights: vec![[0.4, 0.2, 0.1, 0.1, 0.05, 0.05, 0.05, 0.05]; 24],
        }
    } else {
        SkinWeightsIR::Four {
            joints: vec![[0, 1, 0, 0]; 24],
            weights: vec![[0.75, 0.25, 0.0, 0.0]; 24],
        }
    };

    let skeleton = SkeletonIR {
        joints: vec![
            JointIR {
                name: "root".to_owned(),
                parent: None,
                bind_translation: [0.0, 0.0, 0.0],
                bind_rotation: [0.0, 0.0, 0.0, 1.0],
                bind_scale: [1.0, 1.0, 1.0],
                inverse_bind_matrix: [
                    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
                ],
                tail_hint: Some([0.0, 0.5, 0.0]),
            },
            JointIR {
                name: "turret".to_owned(),
                parent: Some(0),
                bind_translation: [0.0, 0.5, 0.0],
                bind_rotation: [0.0, 0.0, 0.0, 1.0],
                bind_scale: [1.0, 1.0, 1.0],
                inverse_bind_matrix: [
                    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, -0.5, 0.0, 1.0,
                ],
                tail_hint: Some([0.0, 1.0, 0.0]),
            },
        ],
    };

    let q_l = amath::qeuler([10.0, 25.0, -5.0]);
    let q_r = [q_l[0], -q_l[1], -q_l[2], q_l[3]];
    let sockets = vec![
        SocketIR {
            name: "AP_DORSAL_PACK".to_owned(),
            parent_joint: Some("turret".to_owned()),
            position: [0.0, 0.6, -0.1],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
            radius_m: 0.08,
            sweep_envelope: Some(SweepEnvelope {
                pitch_deg: [-10.0, 35.0],
                yaw_deg: [-180.0, 180.0],
                fold_deg: [0.0, 45.0],
                swept_radius_m: 0.22,
            }),
            tags: BTreeMap::from([("mount".to_owned(), "dorsal".to_owned())]),
        },
        SocketIR {
            name: "AP_WEAPON_L".to_owned(),
            parent_joint: None,
            position: [0.65, 0.5, 0.0],
            rotation: q_l,
            scale: [1.0, 1.0, 1.0],
            radius_m: 0.04,
            sweep_envelope: Some(SweepEnvelope {
                pitch_deg: [-20.0, 20.0],
                yaw_deg: [-15.0, 15.0],
                fold_deg: [0.0, 90.0],
                swept_radius_m: 0.12,
            }),
            tags: BTreeMap::from([("slot".to_owned(), "weapon".to_owned())]),
        },
        SocketIR {
            name: "AP_WEAPON_R".to_owned(),
            parent_joint: None,
            position: [-0.65, 0.5, 0.0],
            rotation: q_r,
            scale: [1.0, 1.0, 1.0],
            radius_m: 0.04,
            sweep_envelope: Some(SweepEnvelope {
                pitch_deg: [-20.0, 20.0],
                yaw_deg: [-15.0, 15.0],
                fold_deg: [0.0, 90.0],
                swept_radius_m: 0.12,
            }),
            tags: BTreeMap::from([("slot".to_owned(), "weapon".to_owned())]),
        },
    ];

    let mut hull_mat = MaterialSlotIR {
        name: "hull_alloy".to_owned(),
        base_color_factor: [0.5, 0.55, 0.6, 1.0],
        metallic_factor: 0.8,
        roughness_factor: 0.35,
        emissive_factor: [0.0, 0.0, 0.0],
        emissive_strength: 0.0,
        specular_factor: 0.5,
        alpha_mode: AlphaModeIR::Opaque,
        double_sided: false,
        base_color_texture: Some(0),
        normal_texture: None,
        metallic_roughness_texture: None,
        occlusion_texture: None,
        emissive_texture: None,
        material_swaps: BTreeMap::from([
            (
                "arctic".to_owned(),
                MaterialSwapRef {
                    target_material: "materials/hull_arctic.mat".to_owned(),
                    label: Some("Arctic".to_owned()),
                    tags: BTreeMap::from([("theme".to_owned(), "winter".to_owned())]),
                },
            ),
            (
                "desert".to_owned(),
                MaterialSwapRef {
                    target_material: "materials/hull_desert.mat".to_owned(),
                    label: Some("Desert".to_owned()),
                    tags: BTreeMap::new(),
                },
            ),
        ]),
        extra: BTreeMap::new(),
    };
    hull_mat.extra.insert("coat".to_owned(), MetaValue::Str("matte".to_owned()));

    let trim_mat = MaterialSlotIR {
        name: "trim_panel".to_owned(),
        base_color_factor: [0.2, 0.25, 0.3, 1.0],
        metallic_factor: 0.4,
        roughness_factor: 0.6,
        ..MaterialSlotIR::default()
    };

    let tex = TextureIR {
        name: "hull_albedo".to_owned(),
        width: 2,
        height: 2,
        color_space: TextureColorSpace::Srgb,
        semantic: TextureSemantic::BaseColor,
        rgba8: vec![200, 180, 160, 255, 180, 160, 140, 255, 160, 140, 120, 255, 220, 200, 180, 255],
        uri: None,
    };

    let mut ir = AssetIR {
        version: ASSET_IR_VERSION,
        id: "chassis_v1".to_owned(),
        coordinate_system: CoordinateSystem::RightHandedYUpMeters,
        geometry: GeometryIR {
            positions,
            normals,
            tangents,
            bitangents: Vec::new(),
            uv_channels: vec![uv0, uv1],
            colors,
            skin: Some(skin),
            indices,
            submeshes: vec![
                SubmeshIR {
                    name: "hull_upper".to_owned(),
                    material_index: 0,
                    first_index: 0,
                    index_count: 18,
                    zone_bit: Some(0),
                },
                SubmeshIR {
                    name: "hull_lower".to_owned(),
                    material_index: 1,
                    first_index: 18,
                    index_count: 18,
                    zone_bit: Some(1),
                },
            ],
        },
        lods: Vec::new(),
        lod_ratios: Vec::new(),
        morph_targets: Vec::new(),
        skeleton: Some(skeleton),
        sockets,
        materials: vec![hull_mat, trim_mat],
        textures: vec![tex],
        colliders: vec![
            ColliderIR::Aabb { min: [-0.5, 0.0, -0.5], max: [0.5, 1.0, 0.5] },
            ColliderIR::Capsule { a: [0.0, 0.2, 0.0], b: [0.0, 0.8, 0.0], radius: 0.55 },
        ],
        provenance: None,
        metadata: BTreeMap::from([("author".to_owned(), MetaValue::Str("specula".to_owned()))]),
    };
    ir.canonicalize();
    ir
}

fn full_registry() -> CodecRegistry {
    let mut reg = CodecRegistry::new();
    reg.register_exporter(Box::new(GlbCodec)).unwrap();
    reg.register_importer(Box::new(GlbCodec)).unwrap();
    reg.register_exporter(Box::new(GltfCodec)).unwrap();
    reg.register_importer(Box::new(GltfCodec)).unwrap();
    register_interchange_codecs(&mut reg).unwrap();
    reg
}

#[test]
fn roundtrip_gate_glb_and_gltf_full_fidelity_and_determinism() {
    let reg = full_registry();
    for eight in [false, true] {
        let src = build_parametric_socketed_asset(eight);
        let src_audit = AuditEngine::audit(&src, &AuditProfile::solid_printable());
        assert!(src_audit.passed, "source asset must pass solid audit: {:?}", src_audit.findings);

        for fmt in ["glb", "gltf"] {
            let exp_opts = ExportOptions::default();
            let imp_opts = ImportOptions::default();

            let art1 = reg.export_checked(fmt, &src, &exp_opts).expect("export 1");
            let art2 = reg.export_checked(fmt, &src, &exp_opts).expect("export 2");
            assert_eq!(art1.primary_bytes, art2.primary_bytes, "{fmt} primary_bytes must be bit-identical");
            assert_eq!(art1.sidecars, art2.sidecars, "{fmt} sidecars must be bit-identical");

            if fmt == "gltf" {
                assert!(art1.sidecars.contains_key("chassis_v1.bin"));
                let txt = std::str::from_utf8(&art1.primary_bytes).unwrap();
                assert!(txt.contains("KHR_materials_variants"));
                assert!(txt.contains("TEXCOORD_1"));
                assert!(txt.contains("AP_DORSAL_PACK"));
            }

            let out = reg
                .import_checked(fmt, &art1.primary_bytes, &art1.sidecars, &imp_opts)
                .expect("import");
            let out2 = reg
                .import_checked(fmt, &art2.primary_bytes, &art2.sidecars, &imp_opts)
                .expect("import 2");
            let dst = out.asset;

            assert_eq!(dst.coordinate_system, CoordinateSystem::RightHandedYUpMeters);
            assert_eq!(dst.geometry.uv_channels.len(), 2);
            assert_eq!(dst.geometry.tangents.len(), 24);
            assert_eq!(dst.geometry.submeshes[0].zone_bit, Some(0));
            assert_eq!(dst.geometry.submeshes[1].zone_bit, Some(1));
            assert_eq!(dst.sockets.len(), 3);
            let dorsal = dst.sockets.iter().find(|s| s.name == "AP_DORSAL_PACK").unwrap();
            assert_eq!(dorsal.parent_joint.as_deref(), Some("turret"));
            assert_eq!(dorsal.sweep_envelope, src.sockets[0].sweep_envelope);
            assert_eq!(dst.materials.len(), 2);
            assert_eq!(dst.materials[0].material_swaps.len(), 2);
            assert_eq!(dst.textures.len(), 1);
            assert_eq!(dst.textures[0].rgba8, src.textures[0].rgba8);
            assert_eq!(dst.colliders, src.colliders);
            if eight {
                assert!(matches!(dst.geometry.skin, Some(SkinWeightsIR::Eight { .. })));
            } else {
                assert!(matches!(dst.geometry.skin, Some(SkinWeightsIR::Four { .. })));
            }

            // Deterministic synthetic provenance handles on imported GLB/glTF meshes.
            let prov = dst.provenance.as_ref().expect("imported GLB/glTF must carry synthetic provenance");
            assert_eq!(prov, out2.asset.provenance.as_ref().unwrap());
            assert!(prov.find_handle("import::submesh_0").is_some());
            assert!(prov.find_handle("import::submesh_1").is_some());
            assert!(prov.find_handle("import::mat_hull_alloy").is_some());
            assert!(prov.find_handle("import::mat_trim_panel").is_some());
            assert!(prov.find_handle("import::component_0").is_some());
            assert!(prov.find_handle("import::bone_cluster_root").is_some());

            let audit = AuditEngine::audit(&dst, &AuditProfile::solid_printable());
            assert!(audit.passed, "{fmt} imported asset failed audit: {:?}", audit.findings);
            let diff = RoundTripDiff::compare(&src, &dst, &FormatTolerance::strict());
            assert!(diff.passed, "{fmt} failed RoundTripDiff: {:?}", diff.failures);
        }
    }
}

#[test]
fn roundtrip_gate_obj_mtl_with_sockets_swaps_and_ear_clipping() {
    let reg = full_registry();
    let mut src = build_parametric_socketed_asset(false);
    // OBJ is unrigged; clear skeleton/skin and bake AP_DORSAL_PACK to world space (turret y=0.5 + local y=0.6 = 1.1).
    src.skeleton = None;
    src.geometry.skin = None;
    for s in &mut src.sockets {
        if s.parent_joint.as_deref() == Some("turret") {
            s.position[1] += 0.5;
        }
        s.parent_joint = None;
    }
    src.canonicalize();

    let art1 = reg.export_checked("obj", &src, &ExportOptions::default()).unwrap();
    let art2 = reg.export_checked("obj", &src, &ExportOptions::default()).unwrap();
    assert_eq!(art1.primary_bytes, art2.primary_bytes, "OBJ must be bit-identical");
    assert_eq!(art1.sidecars, art2.sidecars, "MTL must be bit-identical");
    assert!(art1.sidecars.contains_key("chassis_v1.mtl"));

    let out = reg
        .import_checked("obj", &art1.primary_bytes, &art1.sidecars, &ImportOptions::default())
        .unwrap();
    let out2 = reg
        .import_checked("obj", &art2.primary_bytes, &art2.sidecars, &ImportOptions::default())
        .unwrap();
    let dst = out.asset;

    let audit = AuditEngine::audit(&dst, &AuditProfile::solid_printable());
    assert!(audit.passed, "OBJ imported asset failed audit: {:?}", audit.findings);
    assert_eq!(dst.sockets.len(), 3);
    assert_eq!(dst.sockets[0].sweep_envelope, src.sockets[0].sweep_envelope);
    assert_eq!(dst.materials[0].material_swaps.len(), 2);
    assert_eq!(dst.materials[0].material_swaps["arctic"].target_material, "materials/hull_arctic.mat");
    let obj_prov = dst.provenance.as_ref().expect("imported OBJ must carry synthetic provenance");
    assert_eq!(obj_prov, out2.asset.provenance.as_ref().unwrap());
    assert!(obj_prov.find_handle("import::submesh_0").is_some());
    assert!(obj_prov.find_handle("import::mat_hull_alloy").is_some());
    assert!(obj_prov.find_handle("import::component_0").is_some());

    let diff = RoundTripDiff::compare(&src, &dst, &FormatTolerance::strict());
    assert!(diff.passed, "OBJ failed RoundTripDiff: {:?}", diff.failures);

    // Concave L-shaped 6-gon + quad + negative relative indices ear-clipping test.
    let ngon_obj = "\
v 0 0 0
v 2 0 0
v 2 1 0
v 1 1 0
v 1 2 0
v 0 2 0
f -6 -5 -4 -3 -2 -1
v 0 0 1
v 1 0 1
v 1 1 1
v 0 1 1
f 7 8 9 10
";
    let imported = ObjCodec
        .import(ngon_obj.as_bytes(), &BTreeMap::new(), &ImportOptions::default())
        .expect("ear-clipping import");
    // 6-gon -> 4 triangles, quad -> 2 triangles => 6 triangles total.
    assert_eq!(imported.asset.geometry.triangle_count(), 6);
    // Concave L-shape has area 3.0 m^2; unit quad has area 1.0 m^2 => total surface area 4.0 m^2.
    let audit_ngon = AuditEngine::audit(&imported.asset, &AuditProfile::universal());
    assert!((audit_ngon.spatial.surface_area_m2 - 4.0).abs() < 1e-5);
}

#[test]
fn roundtrip_gate_stl_binary_ascii_and_solid_header_trap() {
    let reg = full_registry();
    let mut src = build_parametric_socketed_asset(false);
    // STL carries unrigged triangle geometry only (no UVs, sockets, or submesh splits).
    src.skeleton = None;
    src.geometry.skin = None;
    src.sockets.clear();
    src.geometry.uv_channels.clear();
    src.geometry.tangents.clear();
    src.geometry.submeshes = vec![SubmeshIR {
        name: "chassis_v1".to_owned(),
        material_index: 0,
        first_index: 0,
        index_count: 36,
        zone_bit: None,
    }];
    src.canonicalize();

    for (exp_fmt, expected_kind) in [("stl", StlFormat::Binary), ("stl_ascii", StlFormat::Ascii)] {
        let art1 = reg.export_checked(exp_fmt, &src, &ExportOptions::default()).unwrap();
        let art2 = reg.export_checked(exp_fmt, &src, &ExportOptions::default()).unwrap();
        assert_eq!(art1.primary_bytes, art2.primary_bytes, "{exp_fmt} must be bit-identical");
        assert_eq!(detect_stl_format(&art1.primary_bytes).unwrap(), expected_kind);

        let out = reg
            .import_checked("stl", &art1.primary_bytes, &BTreeMap::new(), &ImportOptions::default())
            .unwrap();
        let out2 = reg
            .import_checked("stl", &art2.primary_bytes, &BTreeMap::new(), &ImportOptions::default())
            .unwrap();
        let dst = out.asset;

        let stl_prov = dst.provenance.as_ref().expect("imported STL must carry synthetic provenance");
        assert_eq!(stl_prov, out2.asset.provenance.as_ref().unwrap());
        assert!(stl_prov.find_handle("import::submesh_0").is_some());
        assert!(stl_prov.find_handle("import::mat_stl_default").is_some());
        assert!(stl_prov.find_handle("import::component_0").is_some());

        let audit = AuditEngine::audit(&dst, &AuditProfile::solid_printable());
        assert!(audit.passed, "{exp_fmt} imported asset failed solid audit: {:?}", audit.findings);
        assert!(audit.geometry.is_watertight);
        assert!((audit.geometry.signed_volume_m3 - 1.0).abs() < 1e-6);

        let diff = RoundTripDiff::compare(&src, &dst, &FormatTolerance::strict());
        assert!(diff.passed, "{exp_fmt} failed RoundTripDiff: {:?}", diff.failures);
    }

    // Binary STL "solid " header trap test: starts with "solid trap" in the 80-byte binary header.
    let mut trap_bytes = StlBinaryCodec
        .export(&src, &ExportOptions::default())
        .unwrap()
        .primary_bytes;
    trap_bytes[..10].copy_from_slice(b"solid trap");
    assert_eq!(detect_stl_format(&trap_bytes).unwrap(), StlFormat::Binary);
    let trap_imported = StlCodec
        .import(&trap_bytes, &BTreeMap::new(), &ImportOptions::default())
        .expect("binary STL with 'solid ' header must import cleanly");
    assert_eq!(trap_imported.asset.geometry.triangle_count(), 12);

    // Confirm ASCII codec also works directly.
    let ascii_art = StlAsciiCodec.export(&src, &ExportOptions::default()).unwrap();
    assert_eq!(detect_stl_format(&ascii_art.primary_bytes).unwrap(), StlFormat::Ascii);
}

#[test]
fn obj_adversarial_hardening_overflow_dos_limits_mtl_maps_and_strict_floats() {
    let opts = ImportOptions::default();

    // 1. i64::MIN negative relative face index must return Err, never panic on -i64::MIN.
    let i64_min_obj = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf -9223372036854775808 2 3\n";
    assert_eq!(
        ObjCodec.import(i64_min_obj.as_bytes(), &BTreeMap::new(), &opts).unwrap_err().code,
        CodecErrorCode::InvalidData
    );

    // 2. Memory bypass: raw_pos / raw_uv / raw_norm must enforce max_vertices while pushing.
    let mut tight_v = ImportOptions::default();
    tight_v.limits.max_vertices = 4;
    let many_vt = "vt 0 0\n".repeat(10);
    assert_eq!(
        ObjCodec.import(many_vt.as_bytes(), &BTreeMap::new(), &tight_v).unwrap_err().code,
        CodecErrorCode::LimitExceeded
    );
    let many_vn = "vn 0 1 0\n".repeat(10);
    assert_eq!(
        ObjCodec.import(many_vn.as_bytes(), &BTreeMap::new(), &tight_v).unwrap_err().code,
        CodecErrorCode::LimitExceeded
    );

    // 3. Ear-clipping DoS: >256-gon rejected before ear_clip_polygon; also max_triangles checked before ear_clip.
    let mut big_poly = String::new();
    for i in 0..300 {
        let ang = (i as f32) * 0.02;
        big_poly.push_str(&format!("v {} {} 0\n", ang, ang * 0.5));
    }
    big_poly.push('f');
    for i in 1..=300 {
        big_poly.push_str(&format!(" {i}"));
    }
    big_poly.push('\n');
    assert_eq!(
        ObjCodec.import(big_poly.as_bytes(), &BTreeMap::new(), &opts).unwrap_err().code,
        CodecErrorCode::LimitExceeded
    );

    let mut tight_t = ImportOptions::default();
    tight_t.limits.max_triangles = 3;
    let hex_obj = "v 0 0 0\nv 1 0 0\nv 2 1 0\nv 2 2 0\nv 1 3 0\nv 0 2 0\nf 1 2 3 4 5 6\n";
    assert_eq!(
        ObjCodec.import(hex_obj.as_bytes(), &BTreeMap::new(), &tight_t).unwrap_err().code,
        CodecErrorCode::LimitExceeded
    );

    // 4. ObjCodec::export submesh bounds, u32::MAX index overflow, and name sanitization.
    let mut bad_sub = build_parametric_socketed_asset(false);
    bad_sub.geometry.submeshes[0].first_index = 9999;
    assert_eq!(
        ObjCodec.export(&bad_sub, &ExportOptions::default()).unwrap_err().code,
        CodecErrorCode::InvalidData
    );
    let mut max_idx = AssetIR::new("max_idx");
    max_idx.geometry.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    max_idx.geometry.indices = vec![0, 1, u32::MAX];
    assert_eq!(
        ObjCodec.export(&max_idx, &ExportOptions::default()).unwrap_err().code,
        CodecErrorCode::InvalidData
    );

    // Whitespace/newline sanitization in o/usemtl/newmtl + map_Kd/norm round-trip.
    let mut tex_asset = AssetIR::new("mtl_maps");
    tex_asset.geometry.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    tex_asset.geometry.indices = vec![0, 1, 2];
    tex_asset.geometry.submeshes = vec![SubmeshIR {
        name: "part with\nnewline".into(),
        material_index: 0,
        first_index: 0,
        index_count: 3,
        zone_bit: None,
    }];
    tex_asset.textures = vec![
        TextureIR {
            name: "albedo".into(),
            width: 0,
            height: 0,
            color_space: TextureColorSpace::Srgb,
            semantic: TextureSemantic::BaseColor,
            rgba8: Vec::new(),
            uri: Some("textures/albedo.png".into()),
        },
        TextureIR {
            name: "normal".into(),
            width: 0,
            height: 0,
            color_space: TextureColorSpace::Linear,
            semantic: TextureSemantic::Normal,
            rgba8: Vec::new(),
            uri: Some("textures/normal.png".into()),
        },
    ];
    tex_asset.materials = vec![MaterialSlotIR {
        name: "mat bad\nname".into(),
        base_color_texture: Some(0),
        normal_texture: Some(1),
        ..MaterialSlotIR::default()
    }];
    let exp = ObjCodec.export(&tex_asset, &ExportOptions::default()).expect("export OBJ+MTL");
    let imp = ObjCodec.import(&exp.primary_bytes, &exp.sidecars, &opts).expect("re-import OBJ+MTL");
    assert_eq!(imp.asset.geometry.submeshes[0].name, "part_with_newline");
    assert_eq!(imp.asset.materials[0].name, "mat_bad_name");
    let bc_idx = imp.asset.materials[0].base_color_texture.expect("map_Kd parsed");
    let nm_idx = imp.asset.materials[0].normal_texture.expect("norm parsed");
    assert_eq!(imp.asset.textures[bc_idx].uri.as_deref(), Some("textures/albedo.png"));
    assert_eq!(imp.asset.textures[nm_idx].uri.as_deref(), Some("textures/normal.png"));

    // 5. Malformed/non-finite floats must fail instead of filter_map shifting indices.
    for bad_obj in [
        "v abc 1 2 3\n",
        "v NaN 0 0\n",
        "vt abc 0.5 0.5\n",
        "vn 0 inf 0\n",
        "# specula_socket S - 0 NaN 0 0 0 0 1 1 1 1 0.1\n",
    ] {
        assert_eq!(
            ObjCodec.import(bad_obj.as_bytes(), &BTreeMap::new(), &opts).unwrap_err().code,
            CodecErrorCode::InvalidData,
            "expected InvalidData for: {bad_obj}"
        );
    }
    let bad_mtl = BTreeMap::from([("a.mtl".to_owned(), b"newmtl M\nKd abc 1 0 0\n".to_vec())]);
    let ref_obj = b"mtllib a.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl M\nf 1 2 3\n";
    assert_eq!(
        ObjCodec.import(ref_obj, &bad_mtl, &opts).unwrap_err().code,
        CodecErrorCode::InvalidData
    );
}

#[test]
fn stl_adversarial_hardening_gt3_verts_normal_reset_and_quant_bounds() {
    let opts = ImportOptions::default();

    // 1. ASCII STL facet with >3 vertices must be rejected.
    let quad_stl = "\
solid quad
  facet normal 0 0 1
    outer loop
      vertex 0 0 0
      vertex 1 0 0
      vertex 1 1 0
      vertex 0 1 0
    endloop
  endfacet
endsolid quad
";
    assert_eq!(
        StlCodec.import(quad_stl.as_bytes(), &BTreeMap::new(), &opts).unwrap_err().code,
        CodecErrorCode::InvalidData
    );

    // 2. cur_n must reset per facet (facet 2 omits normal -> must compute its own +Y normal, not inherit +Z).
    let reset_stl = "\
solid reset_test
  facet normal 0 0 1
    outer loop
      vertex 0 0 0
      vertex 1 0 0
      vertex 0 1 0
    endloop
  endfacet
  facet
    outer loop
      vertex 0 0 0
      vertex 0 0 1
      vertex 1 0 0
    endloop
  endfacet
endsolid reset_test
";
    let imp = StlCodec.import(reset_stl.as_bytes(), &BTreeMap::new(), &opts).expect("valid 2-facet STL");
    assert_eq!(imp.asset.geometry.triangle_count(), 2);
    // Second triangle lies in XZ plane with (0,0,0)->(0,0,1)->(1,0,0) => normal +Y.
    let i3 = imp.asset.geometry.indices[3] as usize;
    assert!((imp.asset.geometry.normals[i3][1] - 1.0).abs() < 1e-5);

    // 3. Overflow-prone quantization (|v| > 1e12) and non-finite coords rejected in ASCII and Binary STL.
    let huge_ascii = "\
solid huge
  facet normal 0 0 1
    outer loop
      vertex 1e20 0 0
      vertex 1 0 0
      vertex 0 1 0
    endloop
  endfacet
endsolid huge
";
    assert_eq!(
        StlCodec.import(huge_ascii.as_bytes(), &BTreeMap::new(), &opts).unwrap_err().code,
        CodecErrorCode::InvalidData
    );

    let mut huge_bin = vec![0u8; 84 + 50];
    huge_bin[80..84].copy_from_slice(&1u32.to_le_bytes());
    huge_bin[84 + 12..84 + 16].copy_from_slice(&1e20f32.to_le_bytes());
    assert_eq!(
        StlCodec.import(&huge_bin, &BTreeMap::new(), &opts).unwrap_err().code,
        CodecErrorCode::InvalidData
    );
}

#[test]
fn stl_utf8_multibyte_header_never_panics_and_obj_reserved_stem_exports_safely() {
    let opts = ImportOptions::default();

    // Pass 4 #10: Valid UTF-8 whose 5th byte splits a multibyte char ("€€" is 6 bytes: 3+3) must
    // return InvalidData instead of panicking on a non-char-boundary slice.
    for hostile in ["€€", "  €€", "s€€", "sol€"] {
        let err = detect_stl_format(hostile.as_bytes()).unwrap_err();
        assert_eq!(err.code, CodecErrorCode::InvalidData, "{hostile:?}: {err}");
        let imp_err = StlCodec.import(hostile.as_bytes(), &BTreeMap::new(), &opts).unwrap_err();
        assert_eq!(imp_err.code, CodecErrorCode::InvalidData, "{hostile:?}: {imp_err}");
    }

    // Pass 4 #18: Exporting AssetIR with Windows reserved DOS device stems to OBJ produces valid
    // `_<stem>.mtl` sidecars accepted by CodecRegistry::export_checked / validate_sidecar_path.
    let reg = full_registry();
    for reserved in ["con", "NUL", "aux", "prn", "com1", "LPT9"] {
        let mut ir = AssetIR::new(reserved);
        ir.geometry.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        ir.geometry.indices = vec![0, 1, 2];
        ir.materials.push(MaterialSlotIR {
            name: "mat0".to_owned(),
            ..MaterialSlotIR::default()
        });
        let art = reg
            .export_checked("obj", &ir, &ExportOptions::default())
            .unwrap_or_else(|e| panic!("reserved OBJ id '{reserved}' must export cleanly: {e}"));
        let expected_mtl = format!("_{reserved}.mtl");
        assert!(
            art.sidecars.contains_key(&expected_mtl),
            "expected sidecar '{expected_mtl}', got {:?}",
            art.sidecars.keys().collect::<Vec<_>>()
        );
        let imp = reg
            .import_checked("obj", &art.primary_bytes, &art.sidecars, &opts)
            .unwrap_or_else(|e| panic!("reserved OBJ id '{reserved}' must roundtrip: {e}"));
        assert_eq!(imp.asset.id, reserved);
    }
}
