//! Unit tests for [`super::lod_diff`].

use specula_asset_ir::{AssetIR, GeometryIR, MaterialSlotIR, SubmeshIR};
use specula_core::Json;

use super::{audit_lod_chain, run};

fn make_box(id: &str, min: [f32; 3], max: [f32; 3], name: &str) -> AssetIR {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let mut g = GeometryIR::default();
    let faces: [([[f32; 3]; 4], [f32; 3]); 6] = [
        ([[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], [0.0, 0.0, 1.0]),
        ([[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]], [0.0, 0.0, -1.0]),
        ([[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]], [1.0, 0.0, 0.0]),
        ([[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]], [-1.0, 0.0, 0.0]),
        ([[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]], [0.0, 1.0, 0.0]),
        ([[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]], [0.0, -1.0, 0.0]),
    ];
    for (q, n) in faces {
        let base = g.positions.len() as u32;
        g.positions.extend_from_slice(&q);
        g.normals.extend_from_slice(&[n; 4]);
        g.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    g.submeshes.push(SubmeshIR {
        name: name.to_owned(),
        material_index: 0,
        first_index: 0,
        index_count: g.indices.len() as u32,
        zone_bit: None,
    });
    let mut a = AssetIR::new(id);
    a.geometry = g;
    a.materials.push(MaterialSlotIR { name: "clay".to_owned(), ..MaterialSlotIR::default() });
    a
}

#[test]
fn clean_lod_passes_and_collapsed_shifted_lod_fails() {
    let lod0 = make_box("crate_lod0", [-0.4, 0.0, -0.3], [0.4, 0.8, 0.3], "crate_lod0");
    let lod1_clean = make_box("crate_lod1", [-0.401, 0.0, -0.301], [0.401, 0.801, 0.301], "crate_lod1");
    let (c1, r_ok) = audit_lod_chain(&[("LOD0", &lod0), ("LOD1", &lod1_clean)], 192);
    let (c2, r_ok2) = audit_lod_chain(&[("LOD0", &lod0), ("LOD1", &lod1_clean)], 192);
    assert_eq!(c1.rgba, c2.rgba, "lod_diff canvas must be deterministic");
    assert_eq!(r_ok, r_ok2);
    assert!(r_ok.passed, "near-identical LOD must pass: {}", r_ok.to_json().to_pretty());
    assert!(r_ok.worst_silhouette_iou_pct > 95.0 && r_ok.worst_rms_surface_delta_mm < 2.0);
    assert!(r_ok.worst_p95_normal_drift_deg < 1.0);

    // Heavily collapsed / shifted LOD must fail both surface and silhouette checks.
    let lod2_bad = make_box("crate_lod2", [-0.15, 0.1, -0.15], [0.55, 0.65, 0.25], "crate_lod2");
    let (_, r_bad) = audit_lod_chain(&[("LOD0", &lod0), ("LOD1", &lod1_clean), ("LOD2", &lod2_bad)], 192);
    assert_eq!(r_bad.levels.len(), 2);
    assert!(!r_bad.passed && !r_bad.levels[1].passed, "collapsed LOD must fail: {}", r_bad.to_json().to_pretty());
    assert!(r_bad.worst_silhouette_iou_pct < 85.0 && r_bad.worst_rms_surface_delta_mm > 20.0);

    // Self-baseline run(base, None, size) succeeds cleanly with 100% IoU.
    let out_self = run(&lod0, None, 192);
    assert_eq!(out_self.metrics.get("passed").and_then(Json::as_bool), Some(true));
}
