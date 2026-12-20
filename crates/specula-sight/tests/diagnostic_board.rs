#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use specula_asset_ir::{
    AssetIR, GeometryIR, JointIR, MaterialSlotIR, SkeletonIR, SkinWeightsIR, SubmeshIR,
};
use specula_sight::{
    render_diagnostic_board, run_pass, DiagnosticOptions, HeatmapField, JointOverride, PassKind,
    PoseSpec, SlicePlane,
};

fn box_asset() -> AssetIR {
    // 100 mm × 200 mm × 80 mm box centered at origin, skinned to 2 joints (`root`, `top`).
    let hx = 0.050f32;
    let hy = 0.100f32;
    let hz = 0.040f32;
    let positions = vec![
        [-hx, -hy, -hz],
        [hx, -hy, -hz],
        [hx, hy, -hz],
        [-hx, hy, -hz],
        [-hx, -hy, hz],
        [hx, -hy, hz],
        [hx, hy, hz],
        [-hx, hy, hz],
    ];
    let indices = vec![
        0, 2, 1, 0, 3, 2, // -Z
        4, 5, 6, 4, 6, 7, // +Z
        0, 1, 5, 0, 5, 4, // -Y
        2, 3, 7, 2, 7, 6, // +Y
        0, 4, 7, 0, 7, 3, // -X
        1, 2, 6, 1, 6, 5, // +X
    ];
    let joints: Vec<[u16; 4]> = (0..8)
        .map(|i| if positions[i][1] > 0.0 { [1, 0, 0, 0] } else { [0, 0, 0, 0] })
        .collect();
    let weights: Vec<[f32; 4]> = vec![[1.0, 0.0, 0.0, 0.0]; 8];
    let mut ir = AssetIR::new("unit_box");
    ir.materials.push(MaterialSlotIR { name: "skin".to_owned(), ..MaterialSlotIR::default() });
    ir.geometry = GeometryIR {
        positions,
        normals: vec![[0.0, 1.0, 0.0]; 8],
        indices,
        submeshes: vec![SubmeshIR {
            name: "body".into(),
            material_index: 0,
            first_index: 0,
            index_count: 36,
            zone_bit: None,
        }],
        skin: Some(SkinWeightsIR::Four { joints, weights }),
        ..GeometryIR::default()
    };
    let mut inv0 = [0.0f32; 16];
    inv0[0] = 1.0;
    inv0[5] = 1.0;
    inv0[10] = 1.0;
    inv0[15] = 1.0;
    inv0[13] = hy;
    let mut inv1 = inv0;
    inv1[13] = -hy;
    ir.skeleton = Some(SkeletonIR {
        joints: vec![
            JointIR {
                name: "root".to_owned(),
                parent: None,
                bind_translation: [0.0, -hy, 0.0],
                bind_rotation: [0.0, 0.0, 0.0, 1.0],
                bind_scale: [1.0, 1.0, 1.0],
                inverse_bind_matrix: inv0,
                tail_hint: None,
            },
            JointIR {
                name: "top".to_owned(),
                parent: Some(0),
                bind_translation: [0.0, hy * 2.0, 0.0],
                bind_rotation: [0.0, 0.0, 0.0, 1.0],
                bind_scale: [1.0, 1.0, 1.0],
                inverse_bind_matrix: inv1,
                tail_hint: None,
            },
        ],
    });
    ir
}

#[test]
fn diagnostic_board_measures_exact_slice_and_bone_weight_spans_deterministically() {
    let asset = box_asset();
    let mut targets = BTreeMap::new();
    targets.insert("focus_width_mm".to_owned(), 100.0);
    targets.insert("focus_height_mm".to_owned(), 210.0); // intentional -10 mm delta

    let opts = DiagnosticOptions {
        width: 900,
        pose: None,
        field: HeatmapField::BoneWeight("top".to_owned()),
        focus_box: None,
        view_orbit_deg: (25.0, 12.0, 32.0),
        slice_plane: Some(SlicePlane::SagittalX(0.0)),
        reference: None,
        targets_mm: targets,
        realtime: None,
        clay_hide_hair: false,
    };

    let out_a = render_diagnostic_board(&asset, &opts);
    let out_b = render_diagnostic_board(&asset, &opts);
    assert_eq!(out_a.png_bytes, out_b.png_bytes, "diagnostic board PNG must be bit-identical");
    assert_eq!(out_a.metrics.to_string(), out_b.metrics.to_string(), "JSON metrics must be bit-identical");

    // Verify exact sagittal cross-section spans: Z = 80 mm, Y = 200 mm!
    let slice = out_a.metrics.get("slice").expect("slice object");
    let span_u = slice.get("span_u_mm").and_then(|v| v.as_f64()).unwrap();
    let span_v = slice.get("span_v_mm").and_then(|v| v.as_f64()).unwrap();
    assert!((span_u - 80.0).abs() < 0.05, "sagittal Z span {span_u} != 80.0 mm");
    assert!((span_v - 200.0).abs() < 0.05, "sagittal Y span {span_v} != 200.0 mm");

    // Verify bone weight `top` spans full 100 mm box width & target deviation ranks height (-10 mm) first!
    let cal = out_a.metrics.get("calipers_report").expect("calipers_report");
    let bw = cal.get("calipers").and_then(|c| c.get("bone_ge50_width_mm")).and_then(|v| v.get("measured_mm")).and_then(|v| v.as_f64()).unwrap();
    assert!((bw - 100.0).abs() < 0.05, "bone_ge50_width_mm {bw} != 100.0 mm");
    let top_dev = cal.get("top_deviations").and_then(|v| v.as_array()).unwrap();
    assert_eq!(top_dev[0].get("caliper").and_then(|v| v.as_str()), Some("focus_height_mm"));
    let delta = top_dev[0].get("delta_mm").and_then(|v| v.as_f64()).unwrap();
    assert!((delta + 10.0).abs() < 0.05, "delta {delta} != -10.0 mm");
}

#[test]
fn diagnostic_board_runs_via_pass_kind_with_pose_displacement() {
    let asset = box_asset();
    let mut ov = BTreeMap::new();
    ov.insert(
        "top".to_owned(),
        JointOverride { translation: [0.0, 0.015, 0.0], rotation_euler_deg: [0.0; 3], scale: [1.0; 3] },
    );
    let pose = PoseSpec { name: "lift_15mm".to_owned(), overrides: ov };
    let out = run_pass(PassKind::DiagnosticBoard, &asset, 512, None, Some(&pose));
    assert_eq!(out.pass, "diagnostic_board");
    let max_d = out
        .metrics
        .get("calipers_report")
        .and_then(|c| c.get("field_max"))
        .and_then(|v| v.as_f64())
        .unwrap();
    assert!((max_d - 15.0).abs() < 0.1, "max displacement {max_d} != 15.0 mm");
}
