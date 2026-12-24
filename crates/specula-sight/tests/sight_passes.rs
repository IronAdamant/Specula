//! Comprehensive unit & seeded-fault tests for all 8 superhuman sight passes, the pure-CPU
//! software rasterizer, the 2×2 headless turnaround snapshotter, and bit-identical PNG determinism.

use std::collections::BTreeMap;

use specula_anim::math as amath;
use specula_asset_ir::{
    AssetIR, AuditProfile, ColliderIR, GeometryIR, HandleKind, JointIR, MaterialSlotIR,
    ProvenanceEntry, ProvenanceTableIR, SkeletonIR, SkinWeightsIR, SocketIR, SubmeshIR,
    SweepEnvelope,
};
use specula_core::png;
use specula_sight::{
    passes, render_turnaround_bundle, run_pass, JointOverride, PassKind, PoseSpec,
};

/// Builds a closed watertight box `[min..max]` with UVs, outward normals, and 12 CCW triangles.
fn make_box_geometry(min: [f32; 3], max: [f32; 3]) -> GeometryIR {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let faces: [([[f32; 3]; 4], [f32; 3]); 6] = [
        // +Z front
        ([[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], [0.0, 0.0, 1.0]),
        // -Z back
        ([[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]], [0.0, 0.0, -1.0]),
        // +X right
        ([[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]], [1.0, 0.0, 0.0]),
        // -X left
        ([[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]], [-1.0, 0.0, 0.0]),
        // +Y top
        ([[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]], [0.0, 1.0, 0.0]),
        // -Y bottom
        ([[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]], [0.0, -1.0, 0.0]),
    ];
    let mut g = GeometryIR::default();
    let mut uvs = Vec::with_capacity(24);
    for (fi, (quad, n)) in faces.iter().enumerate() {
        let base = g.positions.len() as u32;
        let col = (fi % 3) as f32 / 3.0;
        let row = (fi / 3) as f32 / 2.0;
        let u_step = 0.30;
        let v_step = 0.45;
        let face_uvs = [
            [col + 0.01, row + 0.01],
            [col + u_step, row + 0.01],
            [col + u_step, row + v_step],
            [col + 0.01, row + v_step],
        ];
        for k in 0..4 {
            g.positions.push(quad[k]);
            g.normals.push(*n);
            uvs.push(face_uvs[k]);
        }
        g.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    g.uv_channels.push(uvs);
    g.submeshes.push(SubmeshIR {
        name: "body".to_owned(),
        material_index: 0,
        first_index: 0,
        index_count: g.indices.len() as u32,
        zone_bit: None,
    });
    g
}

fn make_box_asset(id: &str, min: [f32; 3], max: [f32; 3]) -> AssetIR {
    let mut a = AssetIR::new(id);
    a.geometry = make_box_geometry(min, max);
    a.materials.push(MaterialSlotIR { name: "matte".to_owned(), ..MaterialSlotIR::default() });
    a
}

fn identity_mat4() -> [f32; 16] {
    [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ]
}

fn translate_mat4(t: [f32; 3]) -> [f32; 16] {
    [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        t[0], t[1], t[2], 1.0,
    ]
}

fn assert_valid_nonblank_png(png_bytes: &[u8], expected_w: u32, expected_h: u32, label: &str) {
    let decoded = png::decode(png_bytes)
        .unwrap_or_else(|e| panic!("{label}: PNG decode failed: {e:?}"));
    assert_eq!(decoded.width, expected_w, "{label}: width");
    assert_eq!(decoded.height, expected_h, "{label}: height");
    assert_eq!(
        decoded.rgba.len(),
        (expected_w as usize) * (expected_h as usize) * 4,
        "{label}: rgba len"
    );
    let first = &decoded.rgba[0..4];
    let distinct = decoded.rgba.as_chunks::<4>().0.iter().filter(|px| px.as_slice() != first).count();
    assert!(distinct > 10, "{label}: image appears blank (only {distinct} non-bg pixels)");
}

#[test]
fn all_eight_passes_and_turnaround_decode_and_are_bit_identical() {
    let mut asset = make_box_asset("crate_clean", [-0.4, 0.0, -0.3], [0.4, 1.0, 0.3]);
    asset.colliders.push(ColliderIR::Aabb { min: [-0.4, 0.0, -0.3], max: [0.4, 1.0, 0.3] });
    asset.sockets.push(SocketIR {
        name: "AP_Mount_L".to_owned(),
        parent_joint: None,
        position: [-0.45, 0.5, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0, 1.0, 1.0],
        radius_m: 0.02,
        sweep_envelope: Some(SweepEnvelope {
            pitch_deg: [-20.0, 20.0],
            yaw_deg: [-30.0, 30.0],
            fold_deg: [0.0, 0.0],
            swept_radius_m: 0.15,
        }),
        tags: BTreeMap::new(),
    });
    asset.sockets.push(SocketIR {
        name: "AP_Mount_R".to_owned(),
        parent_joint: None,
        position: [0.45, 0.5, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0, 1.0, 1.0],
        radius_m: 0.02,
        sweep_envelope: None,
        tags: BTreeMap::new(),
    });

    assert_eq!(PassKind::ALL.len(), 18, "PassKind::ALL must expose all 18 promoted passes");
    for kind in PassKind::ALL {
        assert_eq!(PassKind::parse(kind.as_str()), Some(kind), "roundtrip parse {}", kind.as_str());
        let out1 = run_pass(kind, &asset, 192, None, None);
        let out2 = run_pass(kind, &asset, 192, None, None);
        assert_eq!(out1.png_bytes, out2.png_bytes, "pass {} PNG must be bit-identical", kind.as_str());
        assert_eq!(out1.metrics, out2.metrics, "pass {} metrics must be deterministic", kind.as_str());
        assert_valid_nonblank_png(&out1.png_bytes, out1.width, out1.height, kind.as_str());
    }

    let b1 = render_turnaround_bundle(&asset, &AuditProfile::solid_printable());
    let b2 = render_turnaround_bundle(&asset, &AuditProfile::solid_printable());
    assert_eq!(b1.turnaround_png, b2.turnaround_png, "turnaround PNG must be bit-identical");
    assert_valid_nonblank_png(&b1.turnaround_png, 512, 512, "turnaround_bundle");
    assert!(b1.audit_report.passed, "watertight box should pass solid_printable audit");
    assert_eq!(
        b1.manifest_json.get("schema").and_then(|v| v.as_str()),
        Some("specula.mod_manifest.v1")
    );
    assert!(b1.audit_md.contains("Asset Audit: crate_clean (PASS)"));
}

#[test]
fn pass1_region_id_reports_driven_by_handles_and_pixel_coverage() {
    let mut asset = make_box_asset("driven_box", [-0.5, 0.0, -0.5], [0.5, 1.0, 0.5]);
    asset.provenance = Some(ProvenanceTableIR {
        entries: vec![
            ProvenanceEntry {
                handle: HandleKind::DrivenBy("recipe::hull_lower".to_owned()),
                triangle_ranges: vec![(0, 6)],
                vertex_ranges: vec![(0, 12)],
                triangle_count: 6,
                vertex_count: 12,
            },
            ProvenanceEntry {
                handle: HandleKind::DrivenBy("recipe::hull_upper".to_owned()),
                triangle_ranges: vec![(6, 12)],
                vertex_ranges: vec![(12, 24)],
                triangle_count: 6,
                vertex_count: 12,
            },
        ],
    });

    let out = passes::region_id::run(&asset, 256);
    assert_valid_nonblank_png(&out.png_bytes, 256, 256, "region_id");
    let tri_counts = out.metrics.get("region_tri_count").unwrap();
    assert_eq!(tri_counts.get("recipe::hull_lower").and_then(|v| v.as_u64()), Some(6));
    assert_eq!(tri_counts.get("recipe::hull_upper").and_then(|v| v.as_u64()), Some(6));
    let cov = out.metrics.get("region_pixel_coverage_pct").unwrap();
    let p0 = cov.get("recipe::hull_lower").and_then(|v| v.as_f64()).unwrap();
    let p1 = cov.get("recipe::hull_upper").and_then(|v| v.as_f64()).unwrap();
    assert!(p0 > 1.0 && p1 > 1.0 && ((p0 + p1) - 100.0).abs() < 0.01, "p0={p0}, p1={p1}");
    assert_eq!(out.metrics.get("handle_id").and_then(|v| v.as_array()).map(<[_]>::len), Some(2));
}

#[test]
fn pass2_pose_strain_detects_high_edge_strain_and_self_intersection() {
    // Two stacked box segments along +Y rigged to `root` and `upper` joints with a sheared seam
    // and an extreme fold to trigger BOTH >20% edge strain and self-intersection.
    let mut a = make_box_asset("arm_rig", [-0.15, 0.0, -0.15], [0.15, 0.5, 0.15]);
    let upper = make_box_geometry([-0.15, 0.5, -0.15], [0.15, 1.0, 0.15]);
    let base_v = a.geometry.positions.len() as u32;
    a.geometry.positions.extend_from_slice(&upper.positions);
    a.geometry.normals.extend_from_slice(&upper.normals);
    for idx in &upper.indices {
        a.geometry.indices.push(idx + base_v);
    }
    // Add a bridging triangle spanning lower bottom to upper top so folding compresses its edge > 50%.
    a.geometry.indices.extend_from_slice(&[0, base_v + 2, base_v + 3]);

    let mut joints_v = Vec::with_capacity(a.geometry.positions.len());
    let mut weights_v = Vec::with_capacity(a.geometry.positions.len());
    for i in 0..a.geometry.positions.len() {
        if i < base_v as usize {
            joints_v.push([0, 0, 0, 0]);
            weights_v.push([1.0, 0.0, 0.0, 0.0]);
        } else {
            joints_v.push([1, 0, 0, 0]);
            weights_v.push([1.0, 0.0, 0.0, 0.0]);
        }
    }
    a.geometry.skin = Some(SkinWeightsIR::Four { joints: joints_v, weights: weights_v });
    a.skeleton = Some(SkeletonIR {
        joints: vec![
            JointIR {
                name: "root".to_owned(),
                parent: None,
                bind_translation: [0.0, 0.0, 0.0],
                bind_rotation: [0.0, 0.0, 0.0, 1.0],
                bind_scale: [1.0, 1.0, 1.0],
                inverse_bind_matrix: identity_mat4(),
                tail_hint: None,
            },
            JointIR {
                name: "upper".to_owned(),
                parent: Some(0),
                bind_translation: [0.0, 0.5, 0.0],
                bind_rotation: [0.0, 0.0, 0.0, 1.0],
                bind_scale: [1.0, 1.0, 1.0],
                inverse_bind_matrix: translate_mat4([0.0, -0.5, 0.0]),
                tail_hint: None,
            },
        ],
    });

    let mut overrides = BTreeMap::new();
    // Fold upper box 170° back through the lower box.
    overrides.insert("upper".to_owned(), JointOverride::rotate_deg(0.0, 0.0, 170.0));
    let pose = PoseSpec { name: "extreme_fold".to_owned(), overrides };

    let out = passes::pose_strain::run(&a, Some(&pose), 256);
    assert_valid_nonblank_png(&out.png_bytes, out.width, out.height, "pose_strain");
    let max_strain = out.metrics.get("max_edge_strain_pct").and_then(|v| v.as_f64()).unwrap();
    let high_tris = out.metrics.get("high_strain_tri_count").and_then(|v| v.as_u64()).unwrap();
    let self_ix = out.metrics.get("pose_self_intersection_count").and_then(|v| v.as_u64()).unwrap();
    let max_pen = out.metrics.get("max_penetration_mm").and_then(|v| v.as_f64()).unwrap();
    assert!(max_strain > 20.0 && high_tris >= 1, "expected strain > 20%, got {max_strain}%");
    assert!(self_ix >= 1 && max_pen > 0.0, "expected fold self-intersection, got {self_ix} / {max_pen}mm");
}

#[test]
fn pass3_silhouette_diff_measures_exact_match_and_seeded_drift() {
    let target = make_box_asset("target", [-0.5, 0.0, -0.5], [0.5, 1.0, 0.5]);
    let same = passes::silhouette_diff::run(&target, &target, 256);
    assert_valid_nonblank_png(&same.png_bytes, 256, 256, "silhouette_same");
    assert!((same.metrics.get("iou_overlap_pct").and_then(|v| v.as_f64()).unwrap() - 100.0).abs() < 1e-6);
    assert_eq!(same.metrics.get("max_contour_drift_mm").and_then(|v| v.as_f64()), Some(0.0));

    // Shift generated mesh +0.25m on X to trigger large silhouette drift.
    let drifted = make_box_asset("generated", [-0.25, 0.0, -0.5], [0.75, 1.0, 0.5]);
    let diff = passes::silhouette_diff::run(&target, &drifted, 256);
    assert_valid_nonblank_png(&diff.png_bytes, 256, 256, "silhouette_drifted");
    let iou = diff.metrics.get("iou_overlap_pct").and_then(|v| v.as_f64()).unwrap();
    let drift_mm = diff.metrics.get("max_contour_drift_mm").and_then(|v| v.as_f64()).unwrap();
    assert!(iou < 90.0, "expected IoU < 90%, got {iou}");
    assert!(drift_mm > 150.0, "expected drift > 150mm, got {drift_mm}");
}

#[test]
fn pass4_xray_clearance_detects_thin_wall_internal_intersection_and_socket_clip() {
    // Thin-walled slab: 0.8 mm thick along Z, plus an internal piercing baffle triangle and an
    // embedded socket inside the shell.
    let mut a = make_box_asset("thin_slab", [-0.2, 0.0, -0.0004], [0.2, 0.4, 0.0004]);
    let base = a.geometry.positions.len() as u32;
    a.geometry.positions.extend_from_slice(&[
        [-0.05, 0.1, -0.05],
        [0.05, 0.1, 0.05],
        [0.0, 0.3, 0.05],
    ]);
    a.geometry.normals.extend_from_slice(&[[1.0, 0.0, 0.0]; 3]);
    a.geometry.indices.extend_from_slice(&[base, base + 1, base + 2]);
    a.sockets.push(SocketIR {
        name: "AP_Clipped".to_owned(),
        parent_joint: None,
        position: [0.0, 0.2, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0, 1.0, 1.0],
        radius_m: 0.05,
        sweep_envelope: None,
        tags: BTreeMap::new(),
    });

    let out = passes::xray_clearance::run(&a, 256);
    assert_valid_nonblank_png(&out.png_bytes, 256, 256, "xray_clearance");
    let min_wall = out.metrics.get("min_wall_thickness_mm").and_then(|v| v.as_f64()).unwrap();
    let ix = out.metrics.get("internal_intersection_count").and_then(|v| v.as_u64()).unwrap();
    let sock_clr = out.metrics.get("socket_clearance_mm").and_then(|v| v.as_f64()).unwrap();
    assert!(min_wall > 0.0 && min_wall < 1.5, "expected thin wall < 1.5mm, got {min_wall}");
    assert!(ix >= 1, "expected internal intersection >= 1, got {ix}");
    assert!(sock_clr < 0.0, "expected negative socket clearance, got {sock_clr}");
}

#[test]
fn pass5_symmetry_diff_detects_clean_symmetry_and_seeded_asymmetry() {
    let mut sym = make_box_asset("sym", [-0.5, 0.0, -0.3], [0.5, 1.0, 0.3]);
    sym.sockets.push(SocketIR {
        name: "Wing_L".to_owned(),
        parent_joint: None,
        position: [-0.6, 0.5, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        radius_m: 0.01,
        sweep_envelope: None,
        tags: BTreeMap::new(),
    });
    sym.sockets.push(SocketIR {
        name: "Wing_R".to_owned(),
        parent_joint: None,
        position: [0.6, 0.5, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        radius_m: 0.01,
        sweep_envelope: None,
        tags: BTreeMap::new(),
    });

    let clean = passes::symmetry_diff::run(&sym, 192);
    assert!(clean.metrics.get("max_symmetry_drift_mm").and_then(|v| v.as_f64()).unwrap() < 0.01);

    // Seed asymmetry: pull +X vertices out by +60 mm and shift Wing_R by +25 mm.
    let mut asym = sym.clone();
    for p in &mut asym.geometry.positions {
        if p[0] > 0.0 {
            p[0] += 0.06;
        }
    }
    asym.sockets[1].position[0] += 0.025;
    let dirty = passes::symmetry_diff::run(&asym, 192);
    assert_valid_nonblank_png(&dirty.png_bytes, 192, 192, "symmetry_dirty");
    let drift = dirty.metrics.get("max_symmetry_drift_mm").and_then(|v| v.as_f64()).unwrap();
    let delta_mm = dirty.metrics.get("bilateral_socket_deltas").unwrap().as_array().unwrap()[0]
        .get("pos_delta_mm")
        .and_then(|v| v.as_f64())
        .unwrap();
    assert!(drift > 50.0, "expected asymmetry > 50mm, got {drift}");
    assert!(delta_mm > 20.0, "expected bilateral socket delta > 20mm, got {delta_mm}");
}

#[test]
fn pass6_topo_texel_detects_sub_mm_degenerate_tri_and_uv_metrics() {
    let mut a = make_box_asset("topo_test", [-0.5, 0.0, -0.5], [0.5, 1.0, 0.5]);
    // Inject one sub-mm triangle (0.2 mm edges).
    let base = a.geometry.positions.len() as u32;
    a.geometry.positions.extend_from_slice(&[
        [0.0, 0.0, 0.0],
        [0.0002, 0.0, 0.0],
        [0.0, 0.0002, 0.0],
    ]);
    a.geometry.normals.extend_from_slice(&[[0.0, 0.0, 1.0]; 3]);
    a.geometry.uv_channels[0].extend_from_slice(&[[0.0, 0.0], [0.001, 0.0], [0.0, 0.001]]);
    a.geometry.indices.extend_from_slice(&[base, base + 1, base + 2]);

    let out = passes::topo_texel::run(&a, 256);
    assert_valid_nonblank_png(&out.png_bytes, out.width, out.height, "topo_texel");
    assert!(out.metrics.get("sub_mm_degenerate_tri_count").and_then(|v| v.as_u64()).unwrap() >= 1);
    assert!(out.metrics.get("uv_utilization_pct").and_then(|v| v.as_f64()).unwrap() > 10.0);
    let td = out.metrics.get("texel_density_min_max_px_per_m").unwrap().as_array().unwrap();
    assert!(td[1].as_f64().unwrap() > 0.0);
}

#[test]
fn pass7_socket_sweep_detects_overhang_tilt_and_sweep_clipping() {
    let mut a = make_box_asset("turret_hull", [-0.5, 0.0, -0.5], [0.5, 1.0, 0.5]);
    // Oversized collider (+100 mm overhang on +X).
    a.colliders.push(ColliderIR::Aabb { min: [-0.5, 0.0, -0.5], max: [0.6, 1.0, 0.5] });
    // Tilted socket whose sweep cone plunges directly into the hull (-Z into box from +Z face).
    let tilt = amath::qaxis([0.0, 1.0, 0.0], 180.0); // local +Z points into -Z (inside box!)
    let tilt = amath::qmul(tilt, amath::qaxis([0.0, 0.0, 1.0], 25.0));
    a.sockets.push(SocketIR {
        name: "AP_Turret".to_owned(),
        parent_joint: None,
        position: [0.0, 0.5, 0.52],
        rotation: tilt,
        scale: [1.0; 3],
        radius_m: 0.02,
        sweep_envelope: Some(SweepEnvelope {
            pitch_deg: [-25.0, 25.0],
            yaw_deg: [-30.0, 30.0],
            fold_deg: [0.0, 0.0],
            swept_radius_m: 0.4,
        }),
        tags: BTreeMap::new(),
    });

    let out = passes::socket_sweep::run(&a, 256);
    assert_valid_nonblank_png(&out.png_bytes, 256, 256, "socket_sweep");
    let overhang = out.metrics.get("collision_overhang_mm").and_then(|v| v.as_f64()).unwrap();
    let align_deg = out.metrics.get("socket_axis_alignment_deg").and_then(|v| v.as_f64()).unwrap();
    let clip_cm3 = out.metrics.get("sweep_clipping_volume_cm3").and_then(|v| v.as_f64()).unwrap();
    assert!(overhang >= 99.0, "expected >= 99mm overhang, got {overhang}");
    assert!(align_deg >= 20.0, "expected >= 20 deg tilt, got {align_deg}");
    assert!(clip_cm3 > 100.0, "expected sweep clipping > 100 cm3, got {clip_cm3}");
}

#[test]
fn pass8_distance_strip_measures_subpixel_growth_and_aspect_stability() {
    // Tall slender pillar with fine detail triangles so subpixel ratio rises from 2m to 50m.
    let mut a = make_box_asset("pillar", [-0.25, 0.0, -0.25], [0.25, 1.4, 0.25]);
    // Add tiny 1 cm detail triangles on the front face.
    for i in 0..8 {
        let x = -0.2 + i as f32 * 0.05;
        let base = a.geometry.positions.len() as u32;
        a.geometry.positions.extend_from_slice(&[
            [x, 0.7, 0.26],
            [x + 0.01, 0.7, 0.26],
            [x + 0.005, 0.71, 0.26],
        ]);
        a.geometry.normals.extend_from_slice(&[[0.0, 0.0, 1.0]; 3]);
        a.geometry.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    let out = passes::distance_strip::run(&a, 384);
    assert_valid_nonblank_png(&out.png_bytes, out.width, out.height, "distance_strip");
    let sp = out.metrics.get("subpixel_tri_ratio").unwrap();
    let r2 = sp.get("2m").and_then(|v| v.as_f64()).unwrap();
    let r50 = sp.get("50m").and_then(|v| v.as_f64()).unwrap();
    let stability = out.metrics.get("silhouette_aspect_stability").and_then(|v| v.as_f64()).unwrap();
    assert!(r50 >= r2, "expected subpixel ratio to rise with distance: 2m={r2}, 50m={r50}");
    assert!((0.0..=1.0).contains(&stability), "stability out of range: {stability}");
}

#[test]
fn adversarial_sight_bounds_inverted_ranges_canvas_overflow_near_clip_and_offscreen_badges() {
    use specula_sight::geom::triangle_region_map;
    use specula_sight::raster::{Camera, Canvas, Projection};

    // 1. Inverted provenance triangle range (start > end) must not panic.
    let entries = vec![ProvenanceEntry {
        handle: HandleKind::DrivenBy("inverted".into()),
        triangle_ranges: vec![(8, 2), (100, 50)],
        vertex_ranges: vec![],
        triangle_count: 0,
        vertex_count: 0,
    }];
    let map = triangle_region_map(10, &entries);
    assert!(map.iter().all(Option::is_none));

    // 2. Canvas saturating i32 operations never panic on extreme coordinates.
    let mut c = Canvas::new(64, 64, [0, 0, 0, 255]);
    c.fill_rect(i32::MAX - 5, i32::MAX - 5, 100, 100, [255, 0, 0, 255]);
    c.draw_rect_outline(i32::MIN, i32::MIN, i32::MAX, i32::MAX, [0, 255, 0, 255]);
    c.draw_line_2d(i32::MIN, i32::MIN, i32::MAX, i32::MAX, [0, 0, 255, 255]);
    c.draw_label_badge(i32::MAX - 1, i32::MIN, "OFFSCREEN", [255; 4], [0, 0, 0, 255]);
    c.draw_text(i32::MAX - 1, 10, "EXTREME", [255; 4], u32::MAX);

    // 3. Triangle straddling the near plane clips cleanly and pins z = near without dropping.
    let cam = Camera::look_at(
        [0.0, 0.0, 2.0],
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        Projection::Perspective { fov_y_deg: 60.0, near: 0.5, far: 100.0 },
    );
    let mut clip_canvas = Canvas::new(64, 64, [0, 0, 0, 255]);
    // Vertex 0 is behind the near plane (z_world = 1.9 => vz = 0.1 < 0.5), vertices 1 & 2 are in front.
    clip_canvas.draw_triangle_flat(
        &cam,
        [[0.0, 0.0, 1.9], [-1.0, -1.0, 0.0], [1.0, -1.0, 0.0]],
        [200, 100, 50, 255],
        None,
    );
    let lit = clip_canvas
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| **px == [200, 100, 50, 255])
        .count();
    assert!(lit > 10, "near-clipped triangle must rasterize, got only {lit} pixels");

    // 4. Socket projected far off-screen must skip badge without i32 overflow.
    let mut asset = make_box_asset("offscreen_sock", [-0.5, 0.0, -0.5], [0.5, 1.0, 0.5]);
    asset.sockets.push(SocketIR {
        name: "AP_FAR_AWAY".into(),
        parent_joint: None,
        position: [1e8, 1e8, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        radius_m: 0.05,
        sweep_envelope: None,
        tags: BTreeMap::new(),
    });
    let out = passes::socket_sweep::run(&asset, 128);
    assert_valid_nonblank_png(&out.png_bytes, 128, 128, "offscreen_sock");
}

#[test]
fn pass5_symmetry_diff_bounded_on_large_adversarial_mesh() {
    // 6,000 vertices + 6,000 triangles stacked at one cluster (worst-case spatial hash collision).
    let mut a = AssetIR::new("adversarial_sym");
    let n_tris = 6_000usize;
    a.geometry.positions.reserve(n_tris + 2);
    a.geometry.indices.reserve(n_tris * 3);
    a.geometry.positions.push([-0.1, 0.0, 0.0]);
    a.geometry.positions.push([0.1, 0.0, 0.0]);
    for i in 0..n_tris {
        let off = (i as f32) * 1e-6;
        a.geometry.positions.push([off, 0.1 + off, 0.0]);
        let idx = (i + 2) as u32;
        a.geometry.indices.extend_from_slice(&[0, 1, idx]);
    }
    let out = passes::symmetry_diff::run(&a, 128);
    assert_valid_nonblank_png(&out.png_bytes, 128, 128, "adversarial_sym");
    let drift = out.metrics.get("max_symmetry_drift_mm").and_then(|v| v.as_f64()).unwrap();
    assert!(drift.is_finite());
}
