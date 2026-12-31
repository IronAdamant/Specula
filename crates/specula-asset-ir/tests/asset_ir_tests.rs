use std::collections::BTreeMap;
use std::sync::Arc;

use specula_anim::math as amath;
use specula_anim::Skeleton;
use specula_asset_ir::*;
use specula_core::Json;
use specula_model::texgraph::TextureSet;
use specula_model::{
    Bone, Collider, MaterialKind, MaterialPreset, MeshData, Model, ModelExtras,
    ModelLandmark, Part, Rig,
};

fn unit_cube_mesh() -> MeshData {
    // 24 split-normal vertices for a watertight 1x1x1 cube resting on y = 0 (x,z in [-0.5, 0.5]).
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        ([0.0, 0.0, 1.0], [[-0.5, 0.0, 0.5], [0.5, 0.0, 0.5], [0.5, 1.0, 0.5], [-0.5, 1.0, 0.5]]),
        ([0.0, 0.0, -1.0], [[0.5, 0.0, -0.5], [-0.5, 0.0, -0.5], [-0.5, 1.0, -0.5], [0.5, 1.0, -0.5]]),
        ([1.0, 0.0, 0.0], [[0.5, 0.0, 0.5], [0.5, 0.0, -0.5], [0.5, 1.0, -0.5], [0.5, 1.0, 0.5]]),
        ([-1.0, 0.0, 0.0], [[-0.5, 0.0, -0.5], [-0.5, 0.0, 0.5], [-0.5, 1.0, 0.5], [-0.5, 1.0, -0.5]]),
        ([0.0, 1.0, 0.0], [[-0.5, 1.0, 0.5], [0.5, 1.0, 0.5], [0.5, 1.0, -0.5], [-0.5, 1.0, -0.5]]),
        ([0.0, -1.0, 0.0], [[-0.5, 0.0, -0.5], [0.5, 0.0, -0.5], [0.5, 0.0, 0.5], [-0.5, 0.0, 0.5]]),
    ];
    let mut positions = Vec::with_capacity(24);
    let mut normals = Vec::with_capacity(24);
    let mut uvs = Vec::with_capacity(24);
    let mut tangents = Vec::with_capacity(24);
    let mut colors = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    for (fi, (n, verts)) in faces.iter().enumerate() {
        let base = (fi * 4) as u32;
        let t = if n[1].abs() < 0.9 { [1.0, 0.0, 0.0, 1.0] } else { [0.0, 0.0, 1.0, 1.0] };
        let f_uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        for k in 0..4 {
            positions.push(verts[k]);
            normals.push(*n);
            uvs.push(f_uvs[k]);
            tangents.push(t);
            colors.push([180, 120, 60, 255]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    let joints = vec![[0, 1, 0, 0]; 24];
    let weights = vec![[180, 75, 0, 0]; 24];
    MeshData {
        positions,
        normals,
        colors,
        indices,
        parts: vec![
            Part { material: "hull_metal".to_owned(), first_index: 0, index_count: 18, zone_bit: None },
            Part { material: "visor_glass".to_owned(), first_index: 18, index_count: 18, zone_bit: None },
        ],
        joints,
        weights,
        uvs,
        tangents,
        tri_loops: Vec::new(),
        ..MeshData::default()
    }
}

fn sample_model() -> (Model, Skeleton) {
    let mesh = unit_cube_mesh();
    let rig = Rig {
        bones: vec![
            Bone { name: "root".to_owned(), parent: None, head: [0.0, 0.0, 0.0], tail: [0.0, 0.5, 0.0] },
            Bone { name: "turret".to_owned(), parent: Some(0), head: [0.0, 0.5, 0.0], tail: [0.0, 1.0, 0.0] },
        ],
    };
    let skel = Skeleton::from_rig(&rig).expect("valid rig");
    let tex = Arc::new(TextureSet {
        name: "hull_tex".to_owned(),
        size: 2,
        base_color: vec![200u8; 16],
        normal: Some(vec![128, 128, 255, 255, 128, 128, 255, 255, 128, 128, 255, 255, 128, 128, 255, 255]),
        metallic_roughness: vec![255, 128, 200, 255, 255, 128, 200, 255, 255, 128, 200, 255, 255, 128, 200, 255],
        emissive: Some(vec![10u8; 16]),
        alpha_cutoff: 0.5,
        hash: 0xdead_beef_cafe_0001,
        work: 42,
    });
    let frame_rot = quat_to_basis(amath::qaxis([0.0, 1.0, 0.0], 35.0));
    let mut extras = ModelExtras::default();
    extras.textures.push(("hull_metal".to_owned(), tex));
    extras.landmarks.push(ModelLandmark {
        name: "AP_TURRET_TOP".to_owned(),
        bone_idx: Some(1),
        pos: [0.0, 1.1, 0.0],
        frame: frame_rot,
        radius_m: 0.05,
    });
    extras.landmarks.push(ModelLandmark {
        name: "AP_BASE".to_owned(),
        bone_idx: None,
        pos: [0.0, 0.0, 0.6],
        frame: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        radius_m: 0.0,
    });
    let bounds = mesh.bounds();
    let open_edges = mesh.open_edge_count();
    let model = Model {
        name: "test_chassis".to_owned(),
        lods: vec![mesh],
        lod_ratios: vec![1.0],
        collider: Collider::Capsule { a: [0.0, 0.2, 0.0], b: [0.0, 0.8, 0.0], radius: 0.55 },
        materials: vec![
            (
                "hull_metal".to_owned(),
                MaterialPreset {
                    kind: MaterialKind::Standard,
                    color: [0.6, 0.65, 0.7, 1.0],
                    roughness: 0.4,
                    metallic: 0.85,
                    emissive: 0.1,
                    specular: 0.5,
                    opacity: 1.0,
                },
            ),
            (
                "visor_glass".to_owned(),
                MaterialPreset {
                    kind: MaterialKind::Glass,
                    color: [0.2, 0.8, 0.9, 0.5],
                    roughness: 0.1,
                    metallic: 0.0,
                    emissive: 0.0,
                    specular: 0.9,
                    opacity: 0.35,
                },
            ),
        ],
        bounds,
        open_edges,
        hash: 0,
        params: vec![("tier".to_owned(), 2.0)],
        seed: 77,
        budget: (None, None),
        notes: Vec::new(),
        rig: Some(rig),
        extras,
        wind: None,
    };
    (model, skel)
}

#[test]
fn ir_canonicalization_and_stable_fingerprint() {
    let mut a = AssetIR::new("canon_test");
    a.geometry.positions = vec![[-0.0, 1.0, -0.0], [0.5, -0.0, 0.5]];
    a.sockets = vec![
        SocketIR {
            name: "AP_Z".to_owned(),
            parent_joint: None,
            position: [-0.0, 0.0, 1.0],
            rotation: [-0.0, -0.0, -0.0, -1.0],
            scale: [1.0, 1.0, 1.0],
            radius_m: -0.0,
            sweep_envelope: Some(SweepEnvelope {
                pitch_deg: [-15.0, 45.0],
                yaw_deg: [-30.0, 30.0],
                fold_deg: [-0.0, 90.0],
                swept_radius_m: 0.25,
            }),
            tags: BTreeMap::new(),
        },
        SocketIR {
            name: "AP_A".to_owned(),
            parent_joint: None,
            position: [0.0, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
            radius_m: 0.0,
            sweep_envelope: None,
            tags: BTreeMap::new(),
        },
    ];
    let mut b = a.clone();
    b.sockets.reverse();
    b.geometry.positions[0] = [0.0, 1.0, 0.0];
    b.sockets[0].rotation = [0.0, 0.0, 0.0, 1.0];

    assert_eq!(a.content_hash(), b.content_hash());
    a.canonicalize();
    assert_eq!(a.sockets[0].name, "AP_A");
    assert_eq!(a.sockets[1].name, "AP_Z");
    assert_eq!(a.geometry.positions[0][0].to_bits(), 0.0f32.to_bits());
    assert_eq!(a.sockets[1].rotation, [0.0, 0.0, 0.0, 1.0]);

    // 8-influence skinning support & MetaValue JSON round-trip.
    a.geometry.skin = Some(SkinWeightsIR::Eight {
        joints: vec![[0, 1, 2, 3, 4, 5, 6, 7]; 2],
        weights: vec![[0.25, 0.25, 0.1, 0.1, 0.1, 0.1, 0.05, 0.05]; 2],
    });
    assert_eq!(a.geometry.skin.as_ref().unwrap().influences_per_vertex(), 8);
    assert!((a.geometry.skin.as_ref().unwrap().weight_sum(0).unwrap() - 1.0).abs() < 1e-6);

    let mv = MetaValue::Map(BTreeMap::from([
        ("flag".to_owned(), MetaValue::Bool(true)),
        ("count".to_owned(), MetaValue::Int(42)),
        ("ratio".to_owned(), MetaValue::Float(1.25)),
        ("label".to_owned(), MetaValue::Str("test".to_owned())),
    ]));
    let parsed = MetaValue::from_json(&mv.to_json());
    assert_eq!(mv, parsed);
    assert_eq!(a.coordinate_system, CoordinateSystem::RightHandedYUpMeters);
    assert_eq!(
        CoordinateSystem::from_str_tag(CoordinateSystem::RightHandedZUpMeters.as_str()),
        Some(CoordinateSystem::RightHandedZUpMeters)
    );
    assert_eq!(
        a.sockets[1].sweep_envelope.unwrap().fold_deg[0].to_bits(),
        0.0f32.to_bits()
    );

    // Native DrivenBy provenance entry + JSON emission.
    let native_prov = ProvenanceTableIR {
        entries: vec![ProvenanceEntry {
            handle: HandleKind::DrivenBy("recipe::parts[0].body".to_owned()),
            triangle_ranges: vec![(0, 12)],
            vertex_ranges: vec![(0, 24)],
            triangle_count: 12,
            vertex_count: 24,
        }],
    };
    assert_eq!(native_prov.handle_names(), vec!["recipe::parts[0].body"]);
    assert_eq!(
        native_prov.to_json().get("entry_count").and_then(Json::as_u64),
        Some(1)
    );
}

#[test]
fn bridge_lossless_model_round_trip() {
    for c in 0..=255u8 {
        assert_eq!(linear_to_srgb8(srgb8_to_linear(c)), c);
    }
    let q = amath::qeuler([25.0, -40.0, 60.0]);
    let q_back = basis_to_quat(quat_to_basis(q));
    assert!(amath::qdot(q, q_back).abs() > 1.0 - 1e-5);

    let (model, skel) = sample_model();
    let ir = AssetIR::from_specula_model(&model, Some(&skel)).expect("to IR");
    assert_eq!(ir.version, ASSET_IR_VERSION);
    assert_eq!(ir.sockets.len(), 2);
    assert_eq!(ir.textures.len(), 4);

    let restored = ir.to_specula_model().expect("to Model");
    let restored_skel = ir.to_specula_skeleton().expect("to Skeleton").expect("some skeleton");

    assert_eq!(restored.name, model.name);
    assert_eq!(restored.seed, model.seed);
    assert_eq!(restored.collider, model.collider);
    assert_eq!(restored.lods[0].positions, model.lods[0].positions);
    assert_eq!(restored.lods[0].normals, model.lods[0].normals);
    assert_eq!(restored.lods[0].colors, model.lods[0].colors);
    assert_eq!(restored.lods[0].uvs, model.lods[0].uvs);
    assert_eq!(restored.lods[0].tangents, model.lods[0].tangents);
    assert_eq!(restored.lods[0].joints, model.lods[0].joints);
    assert_eq!(restored.lods[0].weights, model.lods[0].weights);
    assert_eq!(restored.lods[0].parts, model.lods[0].parts);
    assert_eq!(restored.rig, model.rig);
    assert_eq!(restored_skel.names, skel.names);
    assert_eq!(restored_skel.parents, skel.parents);
    assert_eq!(restored_skel.tails, skel.tails);
    assert_eq!(restored.extras.textures.len(), 1);
    assert_eq!(restored.extras.textures[0].1.base_color, model.extras.textures[0].1.base_color);
    assert_eq!(restored.extras.textures[0].1.normal, model.extras.textures[0].1.normal);
    assert_eq!(restored.extras.textures[0].1.emissive, model.extras.textures[0].1.emissive);
    assert_eq!(restored.materials.len(), 2);
    assert_eq!(restored.materials[1].1.kind, MaterialKind::Glass);
    assert!((restored.materials[1].1.opacity - 0.35).abs() < 1e-6);

    // Check bone-attached landmark round-tripped back to exact world position & orientation.
    let lm_orig = model.extras.landmarks.iter().find(|l| l.name == "AP_TURRET_TOP").unwrap();
    let lm_back = restored.extras.landmarks.iter().find(|l| l.name == "AP_TURRET_TOP").unwrap();
    assert_eq!(lm_back.bone_idx, Some(1));
    for k in 0..3 {
        assert!((lm_back.pos[k] - lm_orig.pos[k]).abs() < 1e-5);
        for c in 0..3 {
            assert!((lm_back.frame[k][c] - lm_orig.frame[k][c]).abs() < 1e-5);
        }
    }

    // Re-bridging restored model produces a strictly passing RoundTripDiff.
    let ir2 = AssetIR::from_specula_model(&restored, Some(&restored_skel)).expect("re-bridge");
    let diff = RoundTripDiff::compare(&ir, &ir2, &FormatTolerance::strict());
    assert!(diff.passed, "expected strict round-trip pass, failures: {:?}", diff.failures);
}

struct MockCodec;

impl MockCodec {
    fn caps() -> FormatCapabilities {
        FormatCapabilities {
            format_id: "mock_bin".to_owned(),
            display_name: "Mock Binary".to_owned(),
            file_extensions: vec!["mbn".to_owned()],
            supports_import: true,
            supports_export: true,
            supports_skinning: true,
            max_skin_influences: 4,
            max_uv_channels: 2,
            supports_vertex_colors: true,
            supports_tangents: true,
            supports_sockets: true,
            supports_colliders: true,
            supports_material_swaps: true,
            max_vertices_per_submesh: Some(65_535),
        }
    }
}

impl AssetExporter for MockCodec {
    fn capabilities(&self) -> FormatCapabilities {
        MockCodec::caps()
    }
    fn export(&self, asset: &AssetIR, _options: &ExportOptions) -> Result<ExportArtifact, CodecError> {
        let mut sidecars = BTreeMap::new();
        sidecars.insert("meta/hash.txt".to_owned(), asset.content_hash_hex().into_bytes());
        Ok(ExportArtifact {
            format_id: "mock_bin".to_owned(),
            primary_extension: "mbn".to_owned(),
            primary_bytes: asset.id.as_bytes().to_vec(),
            sidecars,
            warnings: vec![CodecWarning::new("demo_note", "geometry", "exported cleanly")],
        })
    }
}

impl AssetImporter for MockCodec {
    fn capabilities(&self) -> FormatCapabilities {
        MockCodec::caps()
    }
    fn import(
        &self,
        primary_bytes: &[u8],
        _sidecars: &BTreeMap<String, Vec<u8>>,
        _options: &ImportOptions,
    ) -> Result<ImportOutcome, CodecError> {
        let id = std::str::from_utf8(primary_bytes)
            .map_err(|e| CodecError::invalid_data("primary", e.to_string()))?;
        Ok(ImportOutcome { asset: AssetIR::new(id), warnings: Vec::new() })
    }
}

#[test]
fn codec_registry_and_boundary_validation() {
    let mut reg = CodecRegistry::new();
    reg.register_exporter(Box::new(MockCodec)).unwrap();
    reg.register_importer(Box::new(MockCodec)).unwrap();
    assert_eq!(reg.exporter_ids(), vec!["mock_bin"]);
    assert!(reg.exporter_for_extension(".MBN").is_some());
    assert!(reg.importer_for_extension("mbn").is_some());

    let ir = AssetIR::new("ship_part");
    let art = reg.export_checked("mock_bin", &ir, &ExportOptions::default()).unwrap();
    assert_eq!(art.primary_bytes, b"ship_part");
    assert!(art.sidecars.contains_key("meta/hash.txt"));

    let out = reg
        .import_checked("mock_bin", &art.primary_bytes, &art.sidecars, &ImportOptions::default())
        .unwrap();
    assert_eq!(out.asset.id, "ship_part");

    // Path traversal & limit checks.
    assert_eq!(validate_sidecar_path("../escape.bin").unwrap_err().code, CodecErrorCode::InvalidPath);
    assert_eq!(validate_sidecar_path("/abs.bin").unwrap_err().code, CodecErrorCode::InvalidPath);
    assert_eq!(validate_sidecar_path("a\\b.bin").unwrap_err().code, CodecErrorCode::InvalidPath);
    assert_eq!(validate_sidecar_path("C:foo.bin").unwrap_err().code, CodecErrorCode::InvalidPath);

    let mut bad_sidecars = BTreeMap::new();
    bad_sidecars.insert("../evil.txt".to_owned(), vec![1, 2, 3]);
    let err = reg
        .import_checked("mock_bin", b"ok", &bad_sidecars, &ImportOptions::default())
        .unwrap_err();
    assert_eq!(err.code, CodecErrorCode::InvalidPath);

    let tiny = ImportOptions {
        limits: CodecLimits { max_input_bytes: 2, ..CodecLimits::default() },
        ..ImportOptions::default()
    };
    let err = reg.import_checked("mock_bin", b"too_large", &BTreeMap::new(), &tiny).unwrap_err();
    assert_eq!(err.code, CodecErrorCode::LimitExceeded);
}

#[test]
fn manifest_json_and_toml_validity() {
    let (model, skel) = sample_model();
    let mut ir = AssetIR::from_specula_model(&model, Some(&skel)).unwrap();
    ir.materials[0].material_swaps.insert(
        "arctic".to_owned(),
        MaterialSwapRef {
            target_material: "materials/hull_arctic.mat".to_owned(),
            label: Some("Arctic Camo".to_owned()),
            tags: BTreeMap::from([("biome".to_owned(), "snow".to_owned())]),
        },
    );
    let audit = AuditEngine::audit(&ir, &AuditProfile::solid_printable());
    let export_paths = BTreeMap::from([("primary".to_owned(), "meshes/test_chassis.glb".to_owned())]);
    let record_hints = BTreeMap::from([
        ("category".to_owned(), MetaValue::Str("vehicle_module".to_owned())),
        ("mass_kg".to_owned(), MetaValue::Float(1250.5)),
        ("destructible".to_owned(), MetaValue::Bool(true)),
    ]);
    let manifest = AssetManifest::from_ir_and_audit(&ir, &audit, export_paths, record_hints);

    let json_text = manifest.to_json_pretty();
    let parsed_json = Json::parse(&json_text).expect("valid manifest JSON");
    assert_eq!(parsed_json.get("schema").and_then(Json::as_str), Some(MANIFEST_SCHEMA));
    assert_eq!(parsed_json.get("asset_id").and_then(Json::as_str), Some("test_chassis"));
    assert_eq!(
        parsed_json.get("audit_summary").and_then(|a| a.get("passed")).and_then(Json::as_bool),
        Some(true)
    );

    let toml_text = manifest.to_toml();
    let parsed_toml = specula_core::toml::parse(&toml_text).expect("valid TOML 1.0");
    assert_eq!(parsed_toml.get("schema").and_then(Json::as_str), Some(MANIFEST_SCHEMA));
    assert_eq!(
        parsed_toml.get("metrics").and_then(|m| m.get("triangle_count")).and_then(Json::as_u64),
        Some(12)
    );
    assert_eq!(
        parsed_toml.get("sockets").and_then(Json::as_array).map(|a| a.len()),
        Some(2)
    );
}

#[test]
fn roundtrip_diff_detects_drift() {
    let (model, skel) = sample_model();
    let src = AssetIR::from_specula_model(&model, Some(&skel)).unwrap();
    let mut dst = src.clone();

    // Perturb position outward, normal, UV, socket, and skin weights beyond strict tolerance.
    dst.geometry.positions[0][0] -= 0.01;
    dst.geometry.normals[0] = [0.0, 1.0, 0.0];
    dst.geometry.uv_channels[0][0][0] += 0.05;
    dst.sockets[0].position[1] += 0.01;
    dst.sockets[0].rotation = amath::qaxis([0.0, 0.0, 1.0], 15.0);
    if let Some(SkinWeightsIR::Four { weights, .. }) = &mut dst.geometry.skin {
        weights[0] = [0.5, 0.2, 0.0, 0.0];
    }

    let diff = RoundTripDiff::compare(&src, &dst, &FormatTolerance::strict());
    assert!(!diff.passed);
    assert!(diff.aabb_drift_m >= 0.009);
    assert!(diff.max_position_drift_m.unwrap() >= 0.009);
    assert!(diff.max_normal_angle_deg.unwrap() > 80.0);
    assert!(diff.max_uv_drift.unwrap() >= 0.049);
    assert!(diff.max_socket_pos_drift_mm >= 9.0);
    assert!(diff.max_socket_rot_drift_deg >= 14.0);
    assert!(diff.max_skin_weight_sum_drift >= 0.29);
    assert!(diff.failures.len() >= 6);
    assert_eq!(diff.to_json().get("passed").and_then(Json::as_bool), Some(false));
}

#[test]
fn bridge_quantize_weights_f64_and_sanitizes_nan_in_eight_influence() {
    let mut ir = AssetIR::new("skin_nan_test");
    ir.geometry.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    ir.geometry.normals = vec![[0.0, 0.0, 1.0]; 3];
    ir.geometry.indices = vec![0, 1, 2];
    ir.geometry.submeshes = vec![SubmeshIR {
        name: "m".into(),
        material_index: 0,
        first_index: 0,
        index_count: 3,
        zone_bit: None,
    }];
    ir.materials.push(MaterialSlotIR { name: "m".into(), ..MaterialSlotIR::default() });
    // Vertex 0: NaN, +Inf, and negative weights must be sanitized to 0 before sorting top-4.
    // Vertex 1: subnormal/tiny weights must still quantize accurately in f64 summing to 255.
    // Vertex 2: normal 8-influence split.
    ir.geometry.skin = Some(SkinWeightsIR::Eight {
        joints: vec![
            [10, 11, 12, 1, 2, 0, 0, 0],
            [3, 4, 0, 0, 0, 0, 0, 0],
            [0, 1, 2, 3, 4, 5, 6, 7],
        ],
        weights: vec![
            [f32::NAN, f32::INFINITY, -5.0, 0.6, 0.4, 0.0, 0.0, 0.0],
            [1e-25, 1e-25, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [0.3, 0.25, 0.2, 0.15, 0.04, 0.03, 0.02, 0.01],
        ],
    });

    let model = ir.to_specula_model().expect("8-influence bridge with NaN/tiny weights");
    let mesh = &model.lods[0];
    // Vertex 0 must pick joints 1 and 2 (0.6 and 0.4), NOT NaN/Inf joints 10/11.
    assert_eq!(mesh.joints[0][0], 1);
    assert_eq!(mesh.joints[0][1], 2);
    assert_eq!(mesh.weights[0].iter().map(|&w| u32::from(w)).sum::<u32>(), 255);
    assert!(mesh.weights[0][0] >= 150 && mesh.weights[0][1] >= 100);
    // Vertex 1 tiny weights sum to 255 cleanly in f64 (1e-25 + 1e-25 < 1e-12 fallback -> [255,0,0,0]).
    assert_eq!(mesh.weights[1].iter().map(|&w| u32::from(w)).sum::<u32>(), 255);
    // Vertex 2 top-4 sum to 255.
    assert_eq!(mesh.weights[2].iter().map(|&w| u32::from(w)).sum::<u32>(), 255);
}

#[test]
fn validate_sidecar_path_rejects_dos_devices_and_trailing_dot_space() {
    let bad = [
        "con",
        "CON.txt",
        "materials/nul.mat",
        "PRN",
        "textures/aux.png",
        "com1",
        "COM9.json",
        "lpt1",
        "LPT9.bin",
        "materials/armor.",
        "materials/armor ",
        "dir./file.mat",
        "dir /file.mat",
    ];
    for p in bad {
        let err = validate_sidecar_path(p).unwrap_err();
        assert_eq!(err.code, CodecErrorCode::InvalidPath, "expected InvalidPath for '{p}'");
    }
    let good = [
        "materials/console.mat",
        "textures/null_mask.png",
        "geometries/com10.mesh",
        "manifests/lpt0.json",
    ];
    for p in good {
        validate_sidecar_path(p).unwrap_or_else(|e| panic!("expected valid path '{p}': {e}"));
    }
}

#[test]
fn codec_limits_validate_ir_rejects_non_finite_coords() {
    let limits = CodecLimits::default();
    let base = || {
        let mut ir = AssetIR::new("finite_check");
        ir.geometry.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        ir.geometry.indices = vec![0, 1, 2];
        ir
    };
    limits.validate_ir(&base()).expect("clean IR passes");

    let mut bad_pos = base();
    bad_pos.geometry.positions[1][0] = f32::NAN;
    assert_eq!(limits.validate_ir(&bad_pos).unwrap_err().code, CodecErrorCode::ValidationFailed);

    let mut bad_sock = base();
    bad_sock.sockets.push(SocketIR {
        name: "AP_INF".into(),
        parent_joint: None,
        position: [0.0, f32::INFINITY, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0, 1.0, 1.0],
        radius_m: 0.1,
        sweep_envelope: None,
        tags: BTreeMap::new(),
    });
    assert_eq!(limits.validate_ir(&bad_sock).unwrap_err().code, CodecErrorCode::ValidationFailed);

    let mut bad_mat = base();
    bad_mat.materials.push(MaterialSlotIR {
        name: "bad".into(),
        roughness_factor: f32::NEG_INFINITY,
        ..MaterialSlotIR::default()
    });
    assert_eq!(limits.validate_ir(&bad_mat).unwrap_err().code, CodecErrorCode::ValidationFailed);

    let mut bad_col = base();
    bad_col.colliders.push(ColliderIR::Capsule { a: [0.0; 3], b: [0.0, 1.0, 0.0], radius: f32::NAN });
    assert_eq!(limits.validate_ir(&bad_col).unwrap_err().code, CodecErrorCode::ValidationFailed);
}

#[test]
fn bridge_populates_and_roundtrips_loop_provenance_from_mesh_data() {
    let (mut model, skel) = sample_model();
    let tri_count = model.lods[0].triangle_count();
    model.lods[0].tri_loops = (0..tri_count)
        .map(|ti| Some(if ti < 6 { "torso.pectoral".to_owned() } else { "torso.abdomen".to_owned() }))
        .collect();

    let ir = AssetIR::from_specula_model(&model, Some(&skel)).expect("bridge with loops");
    let prov = ir.provenance.as_ref().expect("provenance populated from tri_loops");
    assert_eq!(prov.handle_names(), vec!["loop::torso.abdomen", "loop::torso.pectoral"]);
    assert_eq!(prov.loop_handles().len(), 2);
    assert_eq!(prov.tri_to_loop_map(tri_count)[0], Some("torso.pectoral"));
    assert_eq!(prov.tri_to_loop_map(tri_count)[6], Some("torso.abdomen"));

    // Standalone MeshData -> AssetIR bridge also populates provenance identically.
    let direct_ir = AssetIR::from_mesh_data("direct_cube", &model.lods[0]);
    assert_eq!(direct_ir.provenance.as_ref().unwrap().content_hash(), prov.content_hash());

    // Round-trip AssetIR -> Model -> AssetIR preserves tri_loops and provenance hash identically.
    let restored = ir.to_specula_model().expect("to Model");
    assert_eq!(restored.lods[0].tri_loops, model.lods[0].tri_loops);
    let ir2 = AssetIR::from_specula_model(&restored, Some(&skel)).expect("re-bridge");
    assert_eq!(
        ir2.provenance.as_ref().unwrap().content_hash(),
        prov.content_hash()
    );

    // End-to-end live LoopOverrideSet driven from ProvenanceTableIR::vert_to_loop_map.
    let vmap: Vec<Option<String>> = prov
        .vert_to_loop_map(ir.geometry.vertex_count())
        .into_iter()
        .map(|o| o.map(str::to_owned))
        .collect();
    let mut pos = ir.geometry.positions.clone();
    let overrides = specula_model::homo::loop_control::LoopOverrideSet {
        adjustments: vec![specula_model::homo::loop_control::LoopAdjustment {
            loop_prefix: "torso.pectoral".to_owned(),
            normal_offset_mm: 5.0,
            ..Default::default()
        }],
    };
    let moved = overrides.apply_to_mesh(&mut pos, &ir.geometry.normals, &vmap, 1.0);
    assert!(moved > 0);
    assert_ne!(pos, ir.geometry.positions);
}
