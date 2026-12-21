use std::collections::BTreeMap;

use specula_anim::math as amath;
use specula_asset_ir::*;
use specula_interchange::{
    is_usdc_magic, register_interchange_codecs, UsdaCodec, UsdcCodec, USDC_MAGIC,
};

fn build_rich_usda_asset(eight_influences: bool, z_up: bool) -> AssetIR {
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
            colors.push([0.8, 0.6, 0.4, if k == 0 { 0.9 } else { 1.0 }]);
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
        emissive_factor: [0.0, 0.05, 0.1],
        emissive_strength: 1.5,
        specular_factor: 0.5,
        alpha_mode: AlphaModeIR::Opaque,
        double_sided: true,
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
        alpha_mode: AlphaModeIR::Mask { cutoff: 0.45 },
        ..MaterialSlotIR::default()
    };

    let tex = TextureIR {
        name: "hull_albedo".to_owned(),
        width: 256,
        height: 256,
        color_space: TextureColorSpace::Srgb,
        semantic: TextureSemantic::BaseColor,
        rgba8: Vec::new(),
        uri: Some("textures/hull_albedo.png".to_owned()),
    };

    let mut ir = AssetIR {
        version: ASSET_IR_VERSION,
        id: "chassis_v1".to_owned(),
        coordinate_system: if z_up {
            CoordinateSystem::RightHandedZUpMeters
        } else {
            CoordinateSystem::RightHandedYUpMeters
        },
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
        lod_ratios: vec![1.0, 0.5],
        morph_targets: Vec::new(),
        skeleton: Some(skeleton),
        sockets,
        materials: vec![hull_mat, trim_mat],
        textures: vec![tex],
        colliders: vec![
            ColliderIR::Aabb { min: [-0.5, 0.0, -0.5], max: [0.5, 1.0, 0.5] },
            ColliderIR::Capsule { a: [0.0, 0.2, 0.0], b: [0.0, 0.8, 0.0], radius: 0.55 },
            ColliderIR::ConvexHull {
                points: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                indices: vec![0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3],
            },
            ColliderIR::TriangleMesh {
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                indices: vec![0, 1, 2],
            },
        ],
        provenance: None,
        metadata: BTreeMap::from([
            ("author".to_owned(), MetaValue::Str("specula".to_owned())),
            ("tier".to_owned(), MetaValue::Str("hero".to_owned())),
            (
                "tiers".to_owned(),
                MetaValue::Array(vec![
                    MetaValue::Str("hero".to_owned()),
                    MetaValue::Str("line".to_owned()),
                ]),
            ),
        ]),
    };
    ir.canonicalize();
    ir
}

#[test]
fn usda_roundtrip_gate_full_fidelity_and_determinism() {
    let mut reg = CodecRegistry::new();
    register_interchange_codecs(&mut reg).unwrap();
    assert!(reg.exporter("usda").is_some());
    assert!(reg.importer("usda").is_some());
    assert!(reg.exporter_for_extension("usda").is_some());
    assert!(reg.importer_for_extension("usda").is_some());

    for (eight, z_up) in [(false, false), (true, false), (false, true)] {
        let src = build_rich_usda_asset(eight, z_up);
        let src_audit = AuditEngine::audit(&src, &AuditProfile::solid_printable());
        assert!(src_audit.passed, "source asset must pass solid audit: {:?}", src_audit.findings);

        let art1 = reg.export_checked("usda", &src, &ExportOptions::default()).expect("export 1");
        let art2 = reg.export_checked("usda", &src, &ExportOptions::default()).expect("export 2");
        assert_eq!(art1.primary_bytes, art2.primary_bytes, "USDA export must be bit-identical");
        assert!(art1.sidecars.is_empty());

        let text = std::str::from_utf8(&art1.primary_bytes).expect("UTF-8");
        assert!(text.starts_with("#usda 1.0\n"));
        assert!(text.contains("metersPerUnit = 1"));
        assert!(text.contains(if z_up { "upAxis = \"Z\"" } else { "upAxis = \"Y\"" }));
        assert!(text.contains("def SkelRoot \"SkelRoot\""));
        assert!(text.contains("def Skeleton \"Skeleton\""));
        assert!(text.contains("bindTransforms"));
        assert!(text.contains("restTransforms"));
        assert!(text.contains("primvars:st ="));
        assert!(text.contains("primvars:st1 ="));
        assert!(text.contains("primvars:tangents ="));
        assert!(text.contains("primvars:displayColor ="));
        assert!(text.contains("primvars:displayOpacity ="));
        assert!(text.contains("def GeomSubset"));
        assert!(text.contains("AP_DORSAL_PACK"));
        assert!(text.contains("UsdPreviewSurface"));
        assert!(text.contains("variantSet \"tier\""));
        assert!(text.contains("variantSet \"faction\""));
        assert!(!text.contains("\r\n"), "USDA output must use LF line endings only");

        let out1 = reg
            .import_checked("usda", &art1.primary_bytes, &BTreeMap::new(), &ImportOptions::default())
            .expect("import 1");
        let out2 = reg
            .import_checked("usda", &art2.primary_bytes, &BTreeMap::new(), &ImportOptions::default())
            .expect("import 2");
        let dst = out1.asset;

        assert_eq!(dst.id, src.id);
        assert_eq!(dst.coordinate_system, src.coordinate_system);
        assert_eq!(dst.lod_ratios, src.lod_ratios);
        assert_eq!(dst.geometry.uv_channels.len(), 2);
        assert_eq!(dst.geometry.tangents.len(), 24);
        assert_eq!(dst.geometry.colors, src.geometry.colors);
        assert_eq!(dst.geometry.submeshes[0].zone_bit, Some(0));
        assert_eq!(dst.geometry.submeshes[1].zone_bit, Some(1));
        assert_eq!(dst.sockets.len(), 3);
        let dorsal = dst.sockets.iter().find(|s| s.name == "AP_DORSAL_PACK").unwrap();
        assert_eq!(dorsal.parent_joint.as_deref(), Some("turret"));
        assert_eq!(dorsal.sweep_envelope, src.sockets[0].sweep_envelope);
        assert_eq!(dorsal.tags, src.sockets[0].tags);
        assert_eq!(dst.materials.len(), 2);
        assert_eq!(dst.materials[0].material_swaps, src.materials[0].material_swaps);
        assert!(dst.materials[0].double_sided);
        assert_eq!(dst.materials[1].alpha_mode, AlphaModeIR::Mask { cutoff: 0.45 });
        assert_eq!(dst.textures, src.textures);
        assert_eq!(dst.colliders, src.colliders);
        assert_eq!(dst.skeleton, src.skeleton);
        assert_eq!(dst.metadata.get("tier"), Some(&MetaValue::Str("hero".to_owned())));
        if eight {
            assert!(matches!(dst.geometry.skin, Some(SkinWeightsIR::Eight { .. })));
        } else {
            assert!(matches!(dst.geometry.skin, Some(SkinWeightsIR::Four { .. })));
        }

        // Deterministic synthetic provenance handles.
        let prov = dst.provenance.as_ref().expect("imported USDA must carry synthetic provenance");
        assert_eq!(prov, out2.asset.provenance.as_ref().unwrap());
        assert!(prov.find_handle("import::submesh_0").is_some());
        assert!(prov.find_handle("import::submesh_1").is_some());
        assert!(prov.find_handle("import::mat_hull_alloy").is_some());
        assert!(prov.find_handle("import::mat_trim_panel").is_some());
        assert!(prov.find_handle("import::component_0").is_some());
        assert!(prov.find_handle("import::bone_cluster_root").is_some());

        let audit = AuditEngine::audit(&dst, &AuditProfile::solid_printable());
        assert!(audit.passed, "imported USDA failed audit: {:?}", audit.findings);
        let diff = RoundTripDiff::compare(&src, &dst, &FormatTolerance::strict());
        assert!(diff.passed, "USDA failed RoundTripDiff: {:?}", diff.failures);
    }
}

#[test]
fn usda_external_quad_and_loose_socket_import() {
    let text = "\
#usda 1.0
(
    defaultPrim = \"Crate\"
    upAxis = \"Y\"
)
def Xform \"Crate\" {
    def Mesh \"Body\" {
        point3f[] points = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)]
        int[] faceVertexCounts = [4]
        int[] faceVertexIndices = [0, 1, 2, 3]
    }
    def Xform \"AP_HANDLE\" {
        double3 xformOp:translate = (0.5, 0.5, 0)
        quatf xformOp:orient = (1, 0, 0, 0)
        float3 xformOp:scale = (1, 1, 1)
    }
}
";
    let outcome = UsdaCodec
        .import(text.as_bytes(), &BTreeMap::new(), &ImportOptions::default())
        .expect("external quad USDA should import cleanly");
    assert_eq!(outcome.asset.geometry.triangle_count(), 2);
    assert_eq!(outcome.asset.sockets.len(), 1);
    assert_eq!(outcome.asset.sockets[0].name, "AP_HANDLE");
    assert_eq!(outcome.asset.sockets[0].position, [0.5, 0.5, 0.0]);
    assert_eq!(outcome.asset.sockets[0].rotation, [0.0, 0.0, 0.0, 1.0]);
}

#[test]
fn usdc_boundary_and_magic_detection() {
    let caps = UsdcCodec::caps();
    assert_eq!(caps.format_id, "usdc");
    assert_eq!(caps.file_extensions, vec!["usdc".to_owned()]);
    assert!(!caps.supports_import);
    assert!(!caps.supports_export);

    let asset = build_rich_usda_asset(false, false);
    let exp_err = UsdcCodec.export(&asset, &ExportOptions::default()).unwrap_err();
    assert_eq!(exp_err.code, CodecErrorCode::UnsupportedFormat);
    assert!(exp_err.message.contains("Stage B.2"));

    let imp_err = UsdcCodec
        .import(USDC_MAGIC, &BTreeMap::new(), &ImportOptions::default())
        .unwrap_err();
    assert_eq!(imp_err.code, CodecErrorCode::UnsupportedFormat);
    assert!(is_usdc_magic(b"PXR-USDC\x00\x08\x00\x00"));
    assert!(!is_usdc_magic(b"#usda 1.0"));

    let usda_on_usdc = UsdaCodec
        .import(b"PXR-USDC\x00\x08\x00\x00", &BTreeMap::new(), &ImportOptions::default())
        .unwrap_err();
    assert_eq!(usda_on_usdc.code, CodecErrorCode::InvalidData);
    assert!(usda_on_usdc.message.contains("UsdcCodec"));
}

#[test]
fn usda_malformed_and_hostile_inputs_never_panic() {
    let opts = ImportOptions::default();

    // Deeply nested braces.
    let mut deep_braces = String::from("#usda 1.0\n");
    for _ in 0..80 {
        deep_braces.push_str("def Xform \"A\" {\n");
    }
    for _ in 0..80 {
        deep_braces.push_str("}\n");
    }
    let err = UsdaCodec.import(deep_braces.as_bytes(), &BTreeMap::new(), &opts).unwrap_err();
    assert_eq!(err.code, CodecErrorCode::LimitExceeded);

    // Deeply nested arrays.
    let mut deep_arr = String::from("#usda 1.0\ndef Xform \"A\" { int[] x = ");
    for _ in 0..80 {
        deep_arr.push('[');
    }
    for _ in 0..80 {
        deep_arr.push(']');
    }
    deep_arr.push_str(" }\n");
    let err = UsdaCodec.import(deep_arr.as_bytes(), &BTreeMap::new(), &opts).unwrap_err();
    assert_eq!(err.code, CodecErrorCode::LimitExceeded);

    // Huge array exceeding tight CodecLimits.
    let mut tight = ImportOptions::default();
    tight.limits.max_vertices = 8;
    tight.limits.max_triangles = 8;
    let mut huge_arr = String::from("#usda 1.0\ndef Xform \"A\" { int[] x = [");
    for i in 0..200 {
        if i > 0 {
            huge_arr.push(',');
        }
        huge_arr.push('1');
    }
    huge_arr.push_str("] }\n");
    let err = UsdaCodec.import(huge_arr.as_bytes(), &BTreeMap::new(), &tight).unwrap_err();
    assert_eq!(err.code, CodecErrorCode::LimitExceeded);

    // Input byte limit.
    let mut tiny = ImportOptions::default();
    tiny.limits.max_input_bytes = 8;
    let err = UsdaCodec.import(b"#usda 1.0\ndef Xform \"A\" {}", &BTreeMap::new(), &tiny).unwrap_err();
    assert_eq!(err.code, CodecErrorCode::LimitExceeded);

    // Truncated / malformed payloads -> Err(InvalidData), never panic.
    let bad_inputs: &[&[u8]] = &[
        b"",
        b"\xff\xfe\xfd",
        b"not a usda file",
        b"#usda 2.0\n",
        b"#usda 1.0\ndef Xform \"unterminated",
        b"#usda 1.0\ndef Xform \"A\" { /* unclosed comment",
        b"#usda 1.0\ndef Xform \"A\" { string s = \"\"\"unclosed",
        b"#usda 1.0\ndef Xform \"A\" { asset p = @unclosed",
        b"#usda 1.0\ndef Xform \"A\" { point3f[] p = [(0,0,0",
        b"#usda 1.0\ndef Mesh \"M\" { point3f[] points = [(0,0,0),(1,0,0),(0,1,0)] int[] faceVertexCounts = [3] int[] faceVertexIndices = [0, 1, 99] }",
        b"#usda 1.0\ndef Mesh \"M\" { point3f[] points = [(0,0,0),(1,0,0)] int[] faceVertexCounts = [2] int[] faceVertexIndices = [0, 1] }",
        b"#usda 1.0\ndef Xform \"A\" { float x = 1e9999 }",
    ];
    for raw in bad_inputs {
        let res = UsdaCodec.import(raw, &BTreeMap::new(), &opts);
        assert!(res.is_err(), "expected error for malformed input: {:?}", raw);
    }
}

#[test]
fn usda_utf8_string_linear_time_and_multibyte_escape() {
    // 40,000 multi-byte UTF-8 codepoints in a single string literal (O(N^2) would hang for seconds).
    let payload = "🦀".repeat(40_000);
    let doc = format!(
        "#usda 1.0\n(\n    defaultPrim = \"Root\"\n)\ndef Xform \"Root\" {{\n    custom string note = \"{payload}\"\n    custom string esc = \"\\é\"\n}}\n"
    );
    let out = UsdaCodec
        .import(doc.as_bytes(), &BTreeMap::new(), &ImportOptions::default())
        .expect("large UTF-8 string must parse in O(N)");
    assert_eq!(out.asset.id, "Root");
}

#[test]
fn usda_adversarial_f32_overflow_cursor_overflow_geom_subset_mpu_and_reflection() {
    let opts = ImportOptions::default();

    // 1. Finite f64 that overflows f32 to INFINITY (1e300) must fail everywhere.
    let overflow_cases = [
        "#usda 1.0\ndef Mesh \"M\" { point3f[] points = [(1e300, 0, 0), (1, 0, 0), (0, 1, 0)] int[] faceVertexCounts = [3] int[] faceVertexIndices = [0, 1, 2] }",
        "#usda 1.0\ndef Xform \"R\" { def Scope \"Sockets\" { def Xform \"AP_A\" { double3 xformOp:translate = (1e300, 0, 0) } } }",
        "#usda 1.0\ndef Xform \"R\" { def Scope \"Materials\" { def Material \"M\" { def Shader \"S\" { uniform token info:id = \"UsdPreviewSurface\" float inputs:roughness = 1e300 } } } }",
        "#usda 1.0\ndef Xform \"R\" { def Scope \"Colliders\" { def Capsule \"C\" { custom string specula:colliderKind = \"capsule\" custom float specula:radius = 1e300 } } }",
    ];
    for doc in overflow_cases {
        assert_eq!(
            UsdaCodec.import(doc.as_bytes(), &BTreeMap::new(), &opts).unwrap_err().code,
            CodecErrorCode::InvalidData,
            "expected InvalidData for f32 overflow: {doc}"
        );
    }

    // 2. faceVertexCounts overflow (cursor + i64::MAX) must return Err, never panic in format!.
    let cursor_ovf = "#usda 1.0\ndef Mesh \"M\" { point3f[] points = [(0,0,0),(1,0,0),(0,1,0)] int[] faceVertexCounts = [3, 9223372036854775807] int[] faceVertexIndices = [0, 1, 2] }";
    assert_eq!(
        UsdaCodec.import(cursor_ovf.as_bytes(), &BTreeMap::new(), &opts).unwrap_err().code,
        CodecErrorCode::InvalidData
    );

    // 3. Non-contiguous & unsorted GeomSubsets must reorder/group faces cleanly without dropping/corrupting.
    let subset_doc = r#"#usda 1.0
(
    defaultPrim = "Root"
)
def Xform "Root" {
    def Scope "Materials" {
        def Material "MatA" {}
        def Material "MatB" {}
    }
    def Mesh "M" {
        point3f[] points = [(0,0,0), (1,0,0), (0,1,0), (1,1,0), (2,0,0), (2,1,0)]
        int[] faceVertexCounts = [3, 3, 3, 3]
        int[] faceVertexIndices = [0,1,2, 1,3,2, 1,4,3, 4,5,3]
        def GeomSubset "Even" {
            custom int specula:materialIndex = 0
            int[] indices = [2, 0]
        }
        def GeomSubset "Odd" {
            custom int specula:materialIndex = 1
            int[] indices = [3, 1]
        }
    }
}
"#;
    let sub_out = UsdaCodec.import(subset_doc.as_bytes(), &BTreeMap::new(), &opts).expect("non-contiguous GeomSubset");
    assert_eq!(sub_out.asset.geometry.triangle_count(), 4);
    assert_eq!(sub_out.asset.geometry.submeshes.len(), 2);
    assert_eq!(sub_out.asset.geometry.submeshes[0].name, "Even");
    assert_eq!(sub_out.asset.geometry.submeshes[0].first_index, 0);
    assert_eq!(sub_out.asset.geometry.submeshes[0].index_count, 6);
    assert_eq!(sub_out.asset.geometry.submeshes[1].name, "Odd");
    assert_eq!(sub_out.asset.geometry.submeshes[1].first_index, 6);
    assert_eq!(sub_out.asset.geometry.submeshes[1].index_count, 6);
    // Face 2 = [1,4,3], Face 0 = [0,1,2]
    assert_eq!(&sub_out.asset.geometry.indices[0..6], &[1, 4, 3, 0, 1, 2]);
    // Face 3 = [4,5,3], Face 1 = [1,3,2]
    assert_eq!(&sub_out.asset.geometry.indices[6..12], &[4, 5, 3, 1, 3, 2]);

    // 4. metersPerUnit scaling on import + invalid metersPerUnit rejection.
    let cm_doc = r#"#usda 1.0
(
    defaultPrim = "Root"
    metersPerUnit = 0.01
)
def Xform "Root" {
    def Mesh "M" {
        point3f[] points = [(100, 0, 0), (0, 200, 0), (0, 0, 50)]
        int[] faceVertexCounts = [3]
        int[] faceVertexIndices = [0, 1, 2]
    }
    def Scope "Sockets" {
        def Xform "AP_Top" (
            customData = {
                double radius_m = 10
            }
        ) {
            double3 xformOp:translate = (0, 150, 0)
        }
    }
    def Scope "Colliders" {
        def Cube "C0" {
            custom string specula:colliderKind = "aabb"
            custom float3 specula:min = (-50, 0, -50)
            custom float3 specula:max = (50, 100, 50)
        }
    }
}
"#;
    let cm_out = UsdaCodec.import(cm_doc.as_bytes(), &BTreeMap::new(), &opts).expect("cm metersPerUnit");
    assert!((cm_out.asset.geometry.positions[0][0] - 1.0).abs() < 1e-6);
    assert!((cm_out.asset.geometry.positions[1][1] - 2.0).abs() < 1e-6);
    assert!((cm_out.asset.geometry.positions[2][2] - 0.5).abs() < 1e-6);
    assert!((cm_out.asset.sockets[0].position[1] - 1.5).abs() < 1e-6);
    assert!((cm_out.asset.sockets[0].radius_m - 0.1).abs() < 1e-6);
    assert_eq!(
        cm_out.asset.colliders[0],
        ColliderIR::Aabb { min: [-0.5, 0.0, -0.5], max: [0.5, 1.0, 0.5] }
    );
    let bad_mpu = "#usda 1.0\n(\n    metersPerUnit = -1\n)\ndef Xform \"R\" {}\n";
    assert_eq!(
        UsdaCodec.import(bad_mpu.as_bytes(), &BTreeMap::new(), &opts).unwrap_err().code,
        CodecErrorCode::InvalidData
    );

    // 5. Asset path `@`/`\n` and non-finite MetaValue::Float sanitization on export -> re-import cleanly.
    let mut dirty = build_rich_usda_asset(false, false);
    dirty.textures[0].uri = Some("tex@bad\n} def Xform \"Injected\"".to_owned());
    dirty.metadata.insert("nan_meta".to_owned(), MetaValue::Float(f64::NAN));
    let exp = UsdaCodec.export(&dirty, &ExportOptions::default()).expect("sanitized USDA export");
    let text = std::str::from_utf8(&exp.primary_bytes).unwrap();
    assert!(!text.contains("NaN"));
    assert!(
        text.contains("asset inputs:file = @tex_bad_} def Xform \"Injected\"@"),
        "expected sanitized single-line asset path without @ or newline"
    );
    let reimp = UsdaCodec.import(&exp.primary_bytes, &BTreeMap::new(), &opts).expect("re-import sanitized USDA");
    assert_eq!(reimp.asset.geometry.triangle_count(), dirty.geometry.triangle_count());

    // 6. Reflection matrix decomposition (`dot(cross(c0, c1), c2) < 0` -> negate sx and c0).
    let refl_doc = r#"#usda 1.0
(
    defaultPrim = "Root"
)
def Xform "Root" {
    def Skeleton "Skeleton" {
        uniform token[] joints = ["root"]
        uniform matrix4d[] restTransforms = [
            ( (-2, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (1, 2, 3, 1) )
        ]
        uniform matrix4d[] bindTransforms = [
            ( (-2, 0, 0, 0), (0, 1, 0, 0), (0, 0, 1, 0), (1, 2, 3, 1) )
        ]
    }
}
"#;
    let refl_out = UsdaCodec.import(refl_doc.as_bytes(), &BTreeMap::new(), &opts).expect("reflection skeleton");
    let j0 = &refl_out.asset.skeleton.as_ref().unwrap().joints[0];
    assert!((j0.bind_scale[0] + 2.0).abs() < 1e-5, "expected sx = -2.0, got {:?}", j0.bind_scale);
    assert!((j0.bind_scale[1] - 1.0).abs() < 1e-5);
    assert!((j0.bind_scale[2] - 1.0).abs() < 1e-5);
    assert!((j0.bind_rotation[3] - 1.0).abs() < 1e-5, "expected identity quat, got {:?}", j0.bind_rotation);
}
