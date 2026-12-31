#![forbid(unsafe_code)]

use super::*;
use crate::mesh::Part;
use crate::rig::Bone;

fn rot_x(p: D3, deg: f64) -> D3 {
    let (sn, cs) = dmath::sin_cos_deg(deg);
    [p[0], p[1] * cs - p[2] * sn, p[1] * sn + p[2] * cs]
}

#[test]
fn rigid_rotation_preserves_wrapped_offset_and_clearance() {
    let (q0, p_att) = ([0.006f32, 0.006, 0.0], [0.008f32, 0.006, 0.003]);
    let mesh = MeshData {
        positions: vec![[0.0, 0.0, 0.0], [0.02, 0.0, 0.0], [0.0, 0.02, 0.0], p_att],
        normals: vec![[0.0, 0.0, 1.0]; 4],
        indices: vec![0, 1, 2],
        parts: vec![Part { material: "skin".into(), first_index: 0, index_count: 3, zone_bit: None }],
        ..MeshData::default()
    };
    let bindings = vec![AttachBinding { vert: 3, tri: [0, 1, 2], bary: [0.4, 0.3, 0.3], kind: AttachKind::Beard }];
    let wrap = build_wrap_skin_data(&mesh, &[true, true, true, false], &bindings);
    let mut deltas: Vec<MorphDelta> = (0..3)
        .map(|i| {
            let d = sub3(rot_x(f32_d3(mesh.positions[i]), 30.0), f32_d3(mesh.positions[i]));
            MorphDelta { vert: i as u32, dpos: [d[0] as f32, d[1] as f32, d[2] as f32], dnrm: [0.0; 3] }
        })
        .collect();
    let (mut scratch, mut touched) = (vec![([0.0f32; 3], [0.0f32; 3]); 4], Vec::new());
    transfer_wrapped_deltas(&mesh, &wrap, &bindings, 1.0, &mut deltas, &mut scratch, &mut touched);
    let att = deltas.iter().find(|d| d.vert == 3).expect("wrapped delta");
    let (got_p, exp_p) = (add3(f32_d3(p_att), f32_d3(att.dpos)), rot_x(f32_d3(p_att), 30.0));
    let (n1, q1) = (rot_x([0.0, 0.0, 1.0], 30.0), rot_x(f32_d3(q0), 30.0));
    assert!(norm3(sub3(got_p, exp_p)) < 1e-5 && (dot3(sub3(got_p, q1), n1) - 0.003).abs() < 1e-5);
    assert!(norm3(sub3(unit3(add3([0.0, 0.0, 1.0], f32_d3(att.dnrm))), n1)) < 1e-4);
}

#[test]
fn cheek_stretch_lifts_clipping_chord_midpoint_outside_skin() {
    let (cx, cy) = (0.038f32, -0.008f32);
    let mesh = MeshData {
        positions: vec![
            [cx - 0.012, cy - 0.012, 0.0],
            [cx + 0.012, cy - 0.012, 0.0],
            [cx + 0.012, cy + 0.012, 0.0],
            [cx - 0.012, cy + 0.012, 0.0],
            [cx, cy, 0.0005],
            [cx - 0.010, cy, 0.0023],
            [cx + 0.010, cy, 0.0023],
            [cx, cy + 0.010, 0.0023],
        ],
        normals: vec![[0.0, 0.0, 1.0]; 8],
        indices: vec![0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4, 5, 6, 7],
        parts: vec![
            Part { material: "skin".into(), first_index: 0, index_count: 12, zone_bit: None },
            Part { material: "beard_cards".into(), first_index: 12, index_count: 3, zone_bit: None },
        ],
        joints: vec![[0, 1, 0, 0]; 8],
        weights: vec![[204, 51, 0, 0]; 8],
        ..MeshData::default()
    };
    let rig = Rig {
        bones: vec![
            Bone { name: "head".into(), parent: None, head: [0.0, 0.05, -0.05], tail: [0.0, 0.12, -0.05] },
            Bone { name: "jaw".into(), parent: Some(0), head: [0.0, 0.01, -0.03], tail: [0.0, -0.04, 0.02] },
        ],
    };
    let points = BTreeMap::from([
        ("head.mouth.stomion".into(), [0.0, 0.0, 0.01]),
        ("head.face.menton".into(), [0.0, -0.042, 0.0]),
        ("head.mouth.corner_l".into(), [0.026, 0.0, 0.002]),
    ]);
    let lm = HeadLandmarks {
        points,
        head_origin: [0.0, 0.02, -0.04],
        vertex: [0.0, 0.14, -0.04],
        neck_head: [0.0, -0.06, -0.04],
        neck_base_half: [0.06, 0.06],
        neck_mid_radius: 0.055,
        neck_bottom_y: -0.10,
        head_half: [0.075, 0.095],
        head_square: 2.0,
        eye_radius: 0.012,
        eye_opening: 0.028,
        eye_height: 0.010,
        nose_root: 0.014,
        ear_length: 0.062,
        ear_breadth: 0.032,
        ear_protrusion: 0.018,
        ear_thickness: 0.008,
        face_scale: 1.0,
    };
    let atomic = vec![MorphTarget {
        name: "cheekBulge".into(),
        deltas: vec![MorphDelta { vert: 4, dpos: [0.0, 0.0, 0.0030], dnrm: [0.0; 3] }],
    }];
    let spec = PosedWrapSpec {
        weights: &[("cheekBulge", 1.0)],
        jaw_deg: 20.0,
        target_weight: 1.0,
        min_clear_m: 0.0015,
        max_drift_m: 0.00415,
        max_push_m: 0.0040,
    };
    let pushes = enforce_cheek_jaw_posed_wrap_clearance(
        &mesh,
        &lm,
        &rig,
        &[true, true, true, true, true, false, false, false],
        &atomic,
        &[],
        &spec,
    );
    assert!(!pushes.is_empty(), "expected cheek-bridge chord lift");
    let mats = build_jaw_only_skin_mats(&rig, 20.0);
    let posed = |vi: usize, ex: D3| vert_skin_affine(&mesh, &mats, vi).apply(add3(f32_d3(mesh.positions[vi]), ex));
    let p4 = posed(4, [0.0, 0.0, 0.0030]);
    let mid56 = scale3(
        add3(
            posed(5, pushes.get(&5).copied().map_or([0.0; 3], f32_d3)),
            posed(6, pushes.get(&6).copied().map_or([0.0; 3], f32_d3)),
        ),
        0.5,
    );
    let all_p: Vec<D3> = (0..8).map(|i| posed(i, if i == 4 { [0.0, 0.0, 0.0030] } else { [0.0; 3] })).collect();
    let n4 = compute_smooth_skin_normals(&all_p, &[[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]], 8)[4];
    assert!(dot3(sub3(mid56, p4), n4) >= 0.0014, "chord midpoint still clips bulging cheek");
}

#[test]
fn zero_host_delta_emits_zero_pilus_delta() {
    let mesh = MeshData {
        positions: vec![
            [0.02, 0.0, 0.0],
            [0.04, 0.0, 0.0],
            [0.02, 0.02, 0.0],
            [-0.02, 0.0, 0.0],
            [-0.02, 0.02, 0.0],
            [-0.04, 0.0, 0.0],
            [0.025, 0.005, 0.002],
            [-0.025, 0.005, 0.002],
        ],
        normals: vec![[0.0, 0.0, 1.0]; 8],
        indices: vec![0, 1, 2, 3, 4, 5],
        parts: vec![Part { material: "skin".into(), first_index: 0, index_count: 6, zone_bit: None }],
        ..MeshData::default()
    };
    let bindings = vec![
        AttachBinding { vert: 6, tri: [0, 1, 2], bary: [0.5, 0.25, 0.25], kind: AttachKind::Brow },
        AttachBinding { vert: 7, tri: [3, 4, 5], bary: [0.5, 0.25, 0.25], kind: AttachKind::Brow },
    ];
    let wrap = build_wrap_skin_data(&mesh, &[true, true, true, true, true, true, false, false], &bindings);
    let mut deltas = vec![
        MorphDelta { vert: 0, dpos: [0.0, -0.004, 0.001], dnrm: [0.0; 3] },
        MorphDelta { vert: 1, dpos: [0.0, -0.004, 0.001], dnrm: [0.0; 3] },
        MorphDelta { vert: 2, dpos: [0.0, -0.003, 0.001], dnrm: [0.0; 3] },
    ];
    let (mut scratch, mut touched) = (vec![([0.0f32; 3], [0.0f32; 3]); 8], Vec::new());
    transfer_wrapped_deltas(&mesh, &wrap, &bindings, 1.0, &mut deltas, &mut scratch, &mut touched);
    assert!(deltas.iter().any(|d| d.vert == 6) && deltas.iter().all(|d| d.vert != 7));
}
