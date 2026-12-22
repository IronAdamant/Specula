//! Negative-control anti-gaming unit tests for V3-1 (`craft_v3_profile`).

use std::collections::BTreeMap;

use specula_asset_ir::{AssetIR, GeometryIR, MaterialSlotIR, SocketIR, SubmeshIR};
use specula_core::dmath;

use super::audit_ear_cervicomental_v3;

#[test]
fn v3_1_detects_cervicomental_sag_and_submental_flips() {
    let build_profile = |sag_mm: f32| -> AssetIR {
        let prof = [
            [0.090, 1.560],
            [0.067, 1.546 - sag_mm * 0.001],
            [0.044, 1.532],
            [0.046, 1.500],
            [0.050, 1.472],
        ];
        let (mut positions, mut indices) = (Vec::new(), Vec::new());
        for &[z, y] in &prof {
            positions.push([-0.02, y, z]);
            positions.push([0.02, y, z]);
        }
        for r in 0..4u32 {
            let a = r * 2;
            indices.extend_from_slice(&[a, a + 2, a + 1, a + 1, a + 2, a + 3]);
        }
        let n = positions.len();
        let mut asset = AssetIR::new("cerv_test");
        asset.geometry = GeometryIR {
            positions,
            normals: vec![[0.0, 0.0, 1.0]; n],
            indices,
            submeshes: vec![SubmeshIR {
                name: "body".into(),
                material_index: 0,
                first_index: 0,
                index_count: 24,
                zone_bit: None,
            }],
            ..GeometryIR::default()
        };
        asset.materials = vec![MaterialSlotIR { name: "skin_warrior".into(), ..MaterialSlotIR::default() }];
        asset.sockets = vec![SocketIR {
            name: "head.face.menton".into(),
            parent_joint: None,
            position: [0.0, 1.560, 0.090],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            radius_m: 0.0,
            sweep_envelope: None,
            tags: BTreeMap::new(),
        }];
        asset
    };
    let taut = build_profile(0.0);
    let rep_taut = audit_ear_cervicomental_v3(&taut, &taut.geometry.positions, Some(&taut.geometry.positions));
    assert!(rep_taut.passed_cervicomental_gate && rep_taut.submental_sag_mm <= 0.5, "taut failed: {rep_taut:?}");
    let saggy = build_profile(9.0);
    let rep_saggy = audit_ear_cervicomental_v3(&saggy, &saggy.geometry.positions, None);
    assert!(!rep_saggy.passed_cervicomental_gate && rep_saggy.submental_sag_mm > 5.0, "saggy failed: {rep_saggy:?}");
    let mut flipped = taut.geometry.positions.clone();
    flipped.swap(2, 4);
    flipped.swap(3, 5);
    let rep_flip = audit_ear_cervicomental_v3(&taut, &taut.geometry.positions, Some(&flipped));
    assert!(rep_flip.jaw35_submental_flips >= 2 && !rep_flip.passed_cervicomental_gate, "flip failed: {rep_flip:?}");
}

#[test]
fn v3_1_ear_negative_control_rejects_flat_tilted_slab_and_passes_sculpted_pinna() {
    let build_ear = |sculpted: bool| -> AssetIR {
        let (mut pos, mut idx) = (Vec::new(), Vec::new());
        let cols = 20usize;
        for c in 0..=cols {
            let u = c as f32 / cols as f32;
            let z = -0.020 + 0.030 * u;
            let tilt = 0.020 * (1.0 - u);
            let relief = if sculpted {
                let h = 0.0032 * dmath::exp(-(((u - 0.06) / 0.07) * ((u - 0.06) / 0.07)));
                let s = -0.0022 * dmath::exp(-(((u - 0.25) / 0.08) * ((u - 0.25) / 0.08)));
                let ah = 0.0030 * dmath::exp(-(((u - 0.47) / 0.09) * ((u - 0.47) / 0.09)));
                let co = -0.0045 * dmath::exp(-(((u - 0.74) / 0.11) * ((u - 0.74) / 0.11)));
                h + s + ah + co
            } else {
                0.0
            };
            let x_lat = 0.074 + tilt + relief;
            let x_med = 0.074 + tilt - 0.0055;
            pos.extend_from_slice(&[
                [x_lat, 1.59, z],
                [x_lat, 1.65, z],
                [x_med, 1.59, z],
                [x_med, 1.65, z],
            ]);
        }
        for c in 0..cols as u32 {
            let (a, b) = (c * 4, (c + 1) * 4);
            idx.extend_from_slice(&[a, a + 1, b, a + 1, b + 1, b]);
            idx.extend_from_slice(&[a + 2, b + 2, a + 3, a + 3, b + 2, b + 3]);
        }
        let n = pos.len();
        let mut asset = AssetIR::new("ear_test");
        asset.geometry = GeometryIR {
            positions: pos,
            normals: vec![[1.0, 0.0, 0.0]; n],
            indices: idx.clone(),
            submeshes: vec![SubmeshIR {
                name: "body".into(),
                material_index: 0,
                first_index: 0,
                index_count: idx.len() as u32,
                zone_bit: None,
            }],
            ..GeometryIR::default()
        };
        asset.materials = vec![MaterialSlotIR { name: "skin_warrior".into(), ..MaterialSlotIR::default() }];
        let sk = |nm: &str, p: [f32; 3]| SocketIR {
            name: nm.into(),
            parent_joint: None,
            position: p,
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            radius_m: 0.0,
            sweep_envelope: None,
            tags: BTreeMap::new(),
        };
        asset.sockets = vec![
            sk("head.ear_l.top", [0.074, 1.65, -0.005]),
            sk("head.ear_l.bottom", [0.074, 1.59, -0.005]),
            sk("head.ear_l.front", [0.074, 1.62, 0.010]),
            sk("head.ear_l.back", [0.094, 1.62, -0.020]),
        ];
        asset
    };
    let flat = build_ear(false);
    let rf = audit_ear_cervicomental_v3(&flat, &flat.geometry.positions, None);
    assert!(
        !rf.passed_ear_gate && rf.antihelix_ridge_mm < 0.25 && rf.concha_depth_ratio < 0.20,
        "V3-1 MUST reject flat tilted ear slab: {rf:?}"
    );
    let sc = build_ear(true);
    let rs = audit_ear_cervicomental_v3(&sc, &sc.geometry.positions, None);
    assert!(
        rs.passed_ear_gate && rs.antihelix_ridge_mm >= 1.5 && rs.concha_depth_ratio >= 0.42,
        "V3-1 must pass sculpted 4-ring pinna: {rs:?}"
    );
}
