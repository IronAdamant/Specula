//! Negative-control anti-gaming unit tests for V3-4 (`craft_v3_expr`).

use std::collections::BTreeMap;

use specula_asset_ir::{
    AssetIR, GeometryIR, HandleKind, MaterialSlotIR, ProvenanceEntry, ProvenanceTableIR, SocketIR,
    SubmeshIR,
};

use super::{audit_expression_v3, ExpressionV3Input};

fn sock(name: &str, pos: [f32; 3]) -> SocketIR {
    SocketIR {
        name: name.into(), parent_joint: None, position: pos,
        rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], radius_m: 0.0,
        sweep_envelope: None, tags: BTreeMap::new(),
    }
}

fn loop_ent(name: &str, ranges: Vec<(u32, u32)>) -> ProvenanceEntry {
    let tc: usize = ranges.iter().map(|&(a, b)| (b - a) as usize).sum();
    ProvenanceEntry {
        handle: HandleKind::DrivenBy(format!("loop::{name}")),
        triangle_ranges: ranges, vertex_ranges: vec![], triangle_count: tc, vertex_count: 0,
    }
}

fn push_quad(pos: &mut Vec<[f32; 3]>, idx: &mut Vec<u32>, pts: [[f32; 3]; 4]) -> (u32, u32) {
    let t0 = (idx.len() / 3) as u32;
    let b = pos.len() as u32;
    pos.extend_from_slice(&pts);
    idx.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    (t0, t0 + 2)
}

fn build_expr_fixture(mouth_h_m: f32, close_right_eye: bool) -> (AssetIR, Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let (mut pos, mut idx) = (Vec::new(), Vec::new());
    let (ul_t0, ul_t1) = push_quad(&mut pos, &mut idx, [[-0.025, 1.595, 0.095], [0.025, 1.595, 0.095], [0.025, 1.608, 0.095], [-0.025, 1.608, 0.095]]);
    let (ll_t0, ll_t1) = push_quad(&mut pos, &mut idx, [[-0.025, 1.572, 0.095], [0.025, 1.572, 0.095], [0.025, 1.585, 0.095], [-0.025, 1.585, 0.095]]);
    let (leu_t0, leu_t1) = push_quad(&mut pos, &mut idx, [[0.018, 1.656, 0.092], [0.046, 1.656, 0.092], [0.046, 1.666, 0.092], [0.018, 1.666, 0.092]]);
    let (lel_t0, lel_t1) = push_quad(&mut pos, &mut idx, [[0.018, 1.634, 0.092], [0.046, 1.634, 0.092], [0.046, 1.644, 0.092], [0.018, 1.644, 0.092]]);
    let (reu_t0, reu_t1) = push_quad(&mut pos, &mut idx, [[-0.046, 1.656, 0.092], [-0.018, 1.656, 0.092], [-0.018, 1.666, 0.092], [-0.046, 1.666, 0.092]]);
    let (rel_t0, rel_t1) = push_quad(&mut pos, &mut idx, [[-0.046, 1.634, 0.092], [-0.018, 1.634, 0.092], [-0.018, 1.644, 0.092], [-0.046, 1.644, 0.092]]);
    let skin_ic = idx.len() as u32;

    let teeth_fi = idx.len() as u32;
    push_quad(&mut pos, &mut idx, [[-0.018, 1.5955, 0.088], [0.018, 1.5955, 0.088], [0.018, 1.605, 0.088], [-0.018, 1.605, 0.088]]);
    let teeth_ic = idx.len() as u32 - teeth_fi;

    let eye_fi = idx.len() as u32;
    push_quad(&mut pos, &mut idx, [[0.022, 1.644, 0.085], [0.042, 1.644, 0.085], [0.042, 1.656, 0.085], [0.022, 1.656, 0.085]]);
    push_quad(&mut pos, &mut idx, [[-0.042, 1.644, 0.085], [-0.022, 1.644, 0.085], [-0.022, 1.656, 0.085], [-0.042, 1.656, 0.085]]);
    let eye_ic = idx.len() as u32 - eye_fi;

    let mut vo_pos = pos.clone();
    vo_pos[6][1] = 1.595 - mouth_h_m;
    vo_pos[7][1] = 1.595 - mouth_h_m;
    let mut wk_pos = pos.clone();
    wk_pos[8][1] = 1.64415;
    wk_pos[9][1] = 1.64415;
    if close_right_eye {
        wk_pos[16][1] = 1.64415;
        wk_pos[17][1] = 1.64415;
    }

    let n = pos.len();
    let mut asset = AssetIR::new("v3_4_test");
    asset.geometry = GeometryIR {
        positions: pos, normals: vec![[0.0, 0.0, 1.0]; n], indices: idx,
        submeshes: vec![
            SubmeshIR { name: "body".into(), material_index: 0, first_index: 0, index_count: skin_ic, zone_bit: None },
            SubmeshIR { name: "teeth".into(), material_index: 1, first_index: teeth_fi, index_count: teeth_ic, zone_bit: None },
            SubmeshIR { name: "eyes".into(), material_index: 2, first_index: eye_fi, index_count: eye_ic, zone_bit: None },
        ],
        ..GeometryIR::default()
    };
    asset.materials = vec![
        MaterialSlotIR { name: "skin".into(), ..MaterialSlotIR::default() },
        MaterialSlotIR { name: "teeth".into(), ..MaterialSlotIR::default() },
        MaterialSlotIR { name: "eye".into(), ..MaterialSlotIR::default() },
    ];
    asset.sockets = vec![
        sock("head.mouth.stomion", [0.0, 1.590, 0.095]),
        sock("head.mouth.corner_l", [0.025, 1.590, 0.095]),
        sock("head.mouth.corner_r", [-0.025, 1.590, 0.095]),
        sock("head.eye_l.pupil", [0.032, 1.650, 0.085]),
        sock("head.eye_r.pupil", [-0.032, 1.650, 0.085]),
    ];
    asset.provenance = Some(ProvenanceTableIR {
        entries: vec![
            loop_ent("face.mouth_upper_lip", vec![(ul_t0, ul_t1)]),
            loop_ent("face.mouth_lower_lip", vec![(ll_t0, ll_t1)]),
            loop_ent("face.eyelid_upper", vec![(leu_t0, leu_t1), (reu_t0, reu_t1)]),
            loop_ent("face.eyelid_lower", vec![(lel_t0, lel_t1), (rel_t0, rel_t1)]),
        ],
    });
    (asset, vo_pos, wk_pos)
}

/// Mandatory V3-4 negative-control test #1: rejects closed `Viseme::PP` masquerading as `O`.
#[test]
fn v3_4_negative_control_rejects_closed_pp_as_viseme_o() {
    let (ir, pp_pos, wk_pos) = build_expr_fixture(0.0, false);
    let rep = audit_expression_v3(&ir, &ExpressionV3Input {
        rest_pos: &ir.geometry.positions, viseme_o_pos: &pp_pos,
        left_wink_pos: &wk_pos, brow_au4_pos: &ir.geometry.positions,
    });
    assert_eq!(rep.viseme_oo_teeth_semantic_px, 0);
    assert!(rep.oral_aperture_h_mm < 1.0, "PP must have ~0 mm aperture: {rep:?}");
    assert!(!rep.passed_viseme_o_gate, "V3-4 MUST reject closed Viseme::PP masquerading as O: {rep:?}");
    assert!(rep.passed_left_wink_gate, "valid left wink should pass: {rep:?}");
}

/// Mandatory V3-4 negative-control test #2: rejects double-blink masquerading as `LEFT WINK`.
#[test]
fn v3_4_negative_control_rejects_double_blink_as_left_wink() {
    let (ir, vo_pos, dbl_blink_pos) = build_expr_fixture(0.010, true);
    let rep = audit_expression_v3(&ir, &ExpressionV3Input {
        rest_pos: &ir.geometry.positions, viseme_o_pos: &vo_pos,
        left_wink_pos: &dbl_blink_pos, brow_au4_pos: &ir.geometry.positions,
    });
    assert_eq!(rep.wink_left_eye_semantic_px, 0);
    assert!(rep.wink_right_eye_open_ratio < 0.2, "double blink closes right eye: {rep:?}");
    assert!(!rep.passed_left_wink_gate, "V3-4 MUST reject double-blink masquerading as LEFT WINK: {rep:?}");
}
