use std::collections::BTreeMap;

use specula_anim::math as amath;
use specula_asset_ir::*;
use specula_core::Json;

fn clean_cube_ir() -> AssetIR {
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
    let mut indices = Vec::with_capacity(36);
    for (fi, (n, t, verts)) in faces.iter().enumerate() {
        let base = (fi * 4) as u32;
        let u0 = (fi % 3) as f32 * 0.3 + 0.02;
        let v0 = (fi / 3) as f32 * 0.45 + 0.02;
        let f_uvs = [[u0, v0], [u0 + 0.25, v0], [u0 + 0.25, v0 + 0.25], [u0, v0 + 0.25]];
        for k in 0..4 {
            positions.push(verts[k]);
            normals.push(*n);
            tangents.push(*t);
            uv0.push(f_uvs[k]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    let mut ir = AssetIR::new("clean_cube");
    ir.geometry = GeometryIR {
        positions,
        normals,
        tangents,
        bitangents: Vec::new(),
        uv_channels: vec![uv0],
        colors: vec![[1.0; 4]; 24],
        skin: None,
        indices,
        submeshes: vec![SubmeshIR {
            name: "body".to_owned(),
            material_index: 0,
            first_index: 0,
            index_count: 36,
            zone_bit: Some(0),
        }],
    };
    ir.materials = vec![MaterialSlotIR { name: "mat_body".to_owned(), ..MaterialSlotIR::default() }];
    ir
}

#[test]
fn clean_watertight_cube_passes_audit_and_emits_json_and_markdown() {
    let ir = clean_cube_ir();
    let report = AuditEngine::audit(&ir, &AuditProfile::solid_printable());
    assert!(report.passed, "unexpected findings: {:?}", report.findings);
    assert_eq!(report.error_count, 0);
    assert!(report.geometry.is_watertight);
    assert!((report.geometry.signed_volume_m3 - 1.0).abs() < 1e-6);
    assert!((report.spatial.surface_area_m2 - 6.0).abs() < 1e-5);
    assert!(report.spatial.is_ground_snapped);
    let expected_r = 3.0f32.sqrt() * 0.5;
    assert!((report.spatial.bounding_sphere_radius - expected_r).abs() < 1e-3);
    let vc = report.spatial.volume_centroid.expect("watertight volume centroid");
    assert!((vc[0]).abs() < 1e-5 && (vc[1] - 0.5).abs() < 1e-5 && (vc[2]).abs() < 1e-5);
    assert_eq!(report.uv_material.channels[0].island_count, 6);
    assert!(report.uv_material.channels[0].texel_density_cov < 1e-5);

    let json = report.to_json();
    let round = Json::parse(&json.to_pretty()).expect("valid audit JSON");
    assert_eq!(round.get("schema").and_then(Json::as_str), Some(AUDIT_SCHEMA));
    assert_eq!(round.get("passed").and_then(Json::as_bool), Some(true));

    let md = report.to_markdown();
    assert!(md.contains("# Asset Audit: clean_cube (PASS)"));
    assert!(md.contains("## 1. Topology & Budgets"));
    assert!(md.contains("## 5. Sockets"));
}

#[test]
fn fault_open_edge_fails_solid_printable_and_warns_universal() {
    let mut ir = clean_cube_ir();
    ir.geometry.indices.truncate(30); // Remove 1 face (2 triangles -> 4 open edges).
    ir.geometry.submeshes[0].index_count = 30;

    let solid = AuditEngine::audit(&ir, &AuditProfile::solid_printable());
    assert!(!solid.passed);
    assert_eq!(solid.geometry.open_edges, 4);
    assert!(!solid.geometry.is_watertight);
    assert!(solid.has_finding_code("open_edge"));

    let univ = AuditEngine::audit(&ir, &AuditProfile::universal());
    assert!(univ.passed);
    assert_eq!(univ.warning_count, 1);
    assert!(univ.has_finding_code("open_edge"));
}

#[test]
fn fault_non_manifold_edge_detected() {
    let mut ir = clean_cube_ir();
    let extra_idx = ir.geometry.positions.len() as u32;
    ir.geometry.positions.push([0.0, 0.5, 1.2]);
    ir.geometry.normals.push([1.0, 0.0, 0.0]);
    ir.geometry.tangents.push([0.0, 1.0, 0.0, 1.0]);
    ir.geometry.uv_channels[0].push([0.5, 0.5]);
    ir.geometry.colors.push([1.0; 4]);
    // Share edge (0, 1) with a 3rd triangle -> non-manifold edge!
    ir.geometry.indices.extend_from_slice(&[0, 1, extra_idx]);
    ir.geometry.submeshes[0].index_count += 3;

    let report = AuditEngine::audit(&ir, &AuditProfile::universal());
    assert!(!report.passed);
    assert!(report.geometry.non_manifold_edges >= 1);
    assert!(report.has_finding_code("non_manifold_edge"));
}

#[test]
fn fault_winding_conflict_and_inverted_shell_detected() {
    // 1. Flip a single triangle -> adjacent manifold edge winding conflict.
    let mut ir = clean_cube_ir();
    ir.geometry.indices.swap(1, 2);
    let report = AuditEngine::audit(&ir, &AuditProfile::universal());
    assert!(!report.passed);
    assert_eq!(report.geometry.winding_conflicts, 3);
    assert!(report.has_finding_code("winding_conflict"));

    // 2. Flip all triangles -> watertight shell with negative signed volume.
    let mut inv = clean_cube_ir();
    for tri in inv.geometry.indices.as_chunks_mut::<3>().0 {
        tri.swap(1, 2);
    }
    let inv_report = AuditEngine::audit(&inv, &AuditProfile::universal());
    assert!(!inv_report.passed);
    assert!(inv_report.geometry.is_watertight);
    assert!((inv_report.geometry.signed_volume_m3 + 1.0).abs() < 1e-6);
    assert!(inv_report.has_finding_code("inverted_winding"));
}

#[test]
fn fault_nan_and_degenerate_triangle_detected() {
    let mut ir_nan = clean_cube_ir();
    ir_nan.geometry.positions[0][1] = f32::NAN;
    ir_nan.geometry.normals[1][0] = f32::INFINITY;
    let r_nan = AuditEngine::audit(&ir_nan, &AuditProfile::universal());
    assert!(!r_nan.passed);
    assert_eq!(r_nan.geometry.non_finite_positions, 1);
    assert_eq!(r_nan.geometry.non_finite_normals, 1);
    assert!(r_nan.has_finding_code("non_finite_value"));

    let mut ir_deg = clean_cube_ir();
    ir_deg.geometry.indices.extend_from_slice(&[0, 0, 1]);
    ir_deg.geometry.submeshes[0].index_count += 3;
    let r_deg = AuditEngine::audit(&ir_deg, &AuditProfile::universal());
    assert!(!r_deg.passed);
    assert_eq!(r_deg.geometry.degenerate_triangles, 1);
    assert!(r_deg.has_finding_code("degenerate_triangle"));
}

#[test]
fn fault_vertex_cap_overflow_detected() {
    // Generic numeric cap test (e.g. 65_535 16-bit index cap).
    let mut big = AssetIR::new("big_submesh");
    let count = 65_536usize;
    big.geometry.positions = (0..count).map(|i| [i as f32 * 0.001, (i % 3) as f32 * 0.01, 0.0]).collect();
    big.geometry.normals = vec![[0.0, 0.0, 1.0]; count];
    big.geometry.tangents = vec![[1.0, 0.0, 0.0, 1.0]; count];
    big.geometry.uv_channels = vec![vec![[0.5, 0.5]; count]];
    // Reference all 65_536 unique vertices with 21_846 triangles.
    let mut indices = Vec::with_capacity(count + 3);
    let mut i = 0u32;
    while i + 2 < count as u32 {
        indices.extend_from_slice(&[i, i + 1, i + 2]);
        i += 3;
    }
    indices.extend_from_slice(&[0, count as u32 - 2, count as u32 - 1]);
    big.geometry.indices = indices;
    let idx_len = big.geometry.indices.len() as u32;
    big.geometry.submeshes = vec![SubmeshIR {
        name: "oversized".to_owned(),
        material_index: 0,
        first_index: 0,
        index_count: idx_len,
        zone_bit: None,
    }];
    big.materials = vec![MaterialSlotIR { name: "m".to_owned(), ..MaterialSlotIR::default() }];

    let profile = AuditProfile::custom("u16_cap").max_vertices_per_submesh(65_535);
    let report = AuditEngine::audit(&big, &profile);
    assert!(!report.passed);
    assert!(report.topology.submesh_stats[0].exceeds_vertex_cap);
    assert!(report.has_finding_code("vertex_cap_exceeded"));
}

#[test]
fn fault_uv_overflow_and_material_slots_detected() {
    let mut ir = clean_cube_ir();
    ir.geometry.uv_channels[0][0] = [1.25, -0.1];
    ir.materials.push(MaterialSlotIR { name: "unused_slot".to_owned(), ..MaterialSlotIR::default() });

    let strict = AuditProfile::custom("strict_uv").strict_uv_unit_square(true);
    let report = AuditEngine::audit(&ir, &strict);
    assert!(!report.passed);
    assert_eq!(report.uv_material.channels[0].out_of_unit_square_vertices, 1);
    assert!(report.has_finding_code("uv_out_of_unit_square"));
    assert_eq!(report.uv_material.unassigned_material_slots, vec!["unused_slot"]);
    assert!(report.has_finding_code("unassigned_material_slot"));

    // Invalid material slot reference.
    ir.geometry.submeshes[0].material_index = 99;
    let bad_mat = AuditEngine::audit(&ir, &AuditProfile::universal());
    assert!(!bad_mat.passed);
    assert!(bad_mat.has_finding_code("invalid_material_slot"));
}

#[test]
fn fault_asymmetric_and_clipping_sockets_detected() {
    let mut ir = clean_cube_ir();
    let q_l = amath::qeuler([15.0, 20.0, 10.0]);
    let q_r_mirror = [q_l[0], -q_l[1], -q_l[2], q_l[3]];

    // Clean symmetric pair sitting outside the cube (+0.6m / -0.6m in X).
    ir.sockets = vec![
        SocketIR {
            name: "AP_WEAPON_L".to_owned(),
            parent_joint: None,
            position: [0.6, 0.5, 0.0],
            rotation: q_l,
            scale: [1.0, 1.0, 1.0],
            radius_m: 0.02,
            sweep_envelope: None,
            tags: BTreeMap::new(),
        },
        SocketIR {
            name: "AP_WEAPON_R".to_owned(),
            parent_joint: None,
            position: [-0.6, 0.5, 0.0],
            rotation: q_r_mirror,
            scale: [1.0, 1.0, 1.0],
            radius_m: 0.02,
            sweep_envelope: None,
            tags: BTreeMap::new(),
        },
    ];
    let ok = AuditEngine::audit(&ir, &AuditProfile::universal());
    assert!(ok.passed, "unexpected findings: {:?}", ok.findings);
    assert_eq!(ok.sockets.symmetry_pairs.len(), 1);
    assert!(ok.sockets.symmetry_pairs[0].within_tolerance);
    assert!(ok.sockets.symmetry_pairs[0].pos_delta_mm < 1e-3);
    assert!(ok.sockets.symmetry_pairs[0].rot_delta_deg < 1e-2);
    assert!(ok.sockets.entries[0].signed_clearance_m > 0.09);

    // Seed asymmetry in both position (+15 mm) and rotation (+12 deg).
    let mut asym = ir.clone();
    asym.sockets[1].position[1] += 0.015;
    asym.sockets[1].rotation = amath::qmul(amath::qaxis([0.0, 1.0, 0.0], 12.0), q_r_mirror);
    let r_asym = AuditEngine::audit(&asym, &AuditProfile::universal());
    assert!(!r_asym.passed);
    assert!(r_asym.has_finding_code("socket_asymmetry_pos"));
    assert!(r_asym.has_finding_code("socket_asymmetry_rot"));

    // Seed a clipping socket deep inside the cube hull (center [0, 0.5, 0] -> 500 mm inside).
    let mut clip = clean_cube_ir();
    clip.sockets.push(SocketIR {
        name: "AP_CORE_CLIP".to_owned(),
        parent_joint: None,
        position: [0.0, 0.5, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0, 1.0, 1.0],
        radius_m: 0.0,
        sweep_envelope: None,
        tags: BTreeMap::new(),
    });
    let r_clip = AuditEngine::audit(&clip, &AuditProfile::universal());
    assert!(!r_clip.passed);
    assert!(r_clip.sockets.entries[0].is_clipping);
    assert!((r_clip.sockets.entries[0].clip_depth_mm - 500.0).abs() < 1.0);
    assert!(r_clip.has_finding_code("socket_clipping"));
}

#[test]
fn fault_non_unit_normals_tangents_and_duplicates_detected() {
    let mut ir = clean_cube_ir();
    ir.geometry.normals[0] = [0.0, 0.0, 2.5];
    ir.geometry.tangents[0] = [2.0, 0.0, 0.0, 0.5];
    // Duplicate vertex 1 exactly.
    let p = ir.geometry.positions[1];
    let n = ir.geometry.normals[1];
    let t = ir.geometry.tangents[1];
    let uv = ir.geometry.uv_channels[0][1];
    ir.geometry.positions.push(p);
    ir.geometry.normals.push(n);
    ir.geometry.tangents.push(t);
    ir.geometry.uv_channels[0].push(uv);
    ir.geometry.colors.push([1.0; 4]);

    let report = AuditEngine::audit(&ir, &AuditProfile::universal());
    assert!(!report.passed);
    assert_eq!(report.geometry.non_unit_normals, 1);
    assert_eq!(report.geometry.non_unit_tangents, 1);
    assert!(report.geometry.duplicate_vertices >= 1);
    assert!(report.has_finding_code("non_unit_normal"));
    assert!(report.has_finding_code("non_unit_tangent"));
    assert!(report.has_finding_code("duplicate_vertices"));
}

#[test]
fn fault_nan_socket_symmetry_and_degenerate_triangle_closest_point() {
    let mut ir = clean_cube_ir();
    // Add a degenerate zero-area triangle so closest_point_on_triangle hits zero denominators.
    let base = ir.geometry.positions.len() as u32;
    ir.geometry.positions.extend_from_slice(&[[0.0, 0.0, 0.0]; 3]);
    ir.geometry.normals.extend_from_slice(&[[0.0, 1.0, 0.0]; 3]);
    ir.geometry.tangents.extend_from_slice(&[[1.0, 0.0, 0.0, 1.0]; 3]);
    ir.geometry.uv_channels[0].extend_from_slice(&[[0.0, 0.0]; 3]);
    ir.geometry.colors.extend_from_slice(&[[1.0; 4]; 3]);
    ir.geometry.indices.extend_from_slice(&[base, base + 1, base + 2]);

    ir.sockets.push(SocketIR {
        name: "AP_Wing_L".into(),
        parent_joint: None,
        position: [0.6, 0.5, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        radius_m: 0.02,
        sweep_envelope: None,
        tags: BTreeMap::new(),
    });
    ir.sockets.push(SocketIR {
        name: "AP_Wing_R".into(),
        parent_joint: None,
        position: [f32::NAN, 0.5, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        radius_m: 0.02,
        sweep_envelope: None,
        tags: BTreeMap::new(),
    });

    let report = AuditEngine::audit(&ir, &AuditProfile::universal());
    assert!(!report.passed);
    assert!(report.sockets.entries[0].nearest_triangle_distance_m.is_finite());
    assert_eq!(report.sockets.symmetry_pairs.len(), 1);
    assert!(!report.sockets.symmetry_pairs[0].within_tolerance);
    assert!(report.has_finding_code("socket_asymmetry_pos"));
}
